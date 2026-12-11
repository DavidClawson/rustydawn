# The oracle: the real game, run headless

rustydawn's baseline is checked against the real game. The Remastered
Collection ships its Tiberian Dawn logic as `TiberianDawn.dll`. That DLL is built
from the same GPLv3 source that rustydawn ports, and it exports a headless API
(`DLLInterface.cpp`). `driver.c` is a small 32-bit Windows program that loads
the DLL from your own install. It starts a scenario (a campaign map, or a test
map of rustydawn's own), advances it tick by tick and prints every object's
state. It runs under Wine; Steam's Proton is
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
tools/oracle/run.sh SCG01EA 0 --shroud           # the player's shroud, drawn
tools/oracle/run.sh tools/oracle/scenarios/GUARDS.INI 300   # a test map (any path ending .INI)
tools/oracle/run.sh tools/oracle/scenarios/ORDERS.INI 300 --commands tools/oracle/scenarios/ORDERS.CMD
tools/oracle/compare.py                          # rustydawn vs the game: tick 0, every map
tools/oracle/compare.py --ticks 30 SCG01EA       # the first tick where they part
tools/oracle/playthrough.py SCG01EA --wait 1500  # a bot's command log that plays the mission
tools/oracle/compare.py --play --ticks 3000 SCG01EA   # that log, in both engines
tools/oracle/compare.py --ticks 3000 --commands orders.cmd SCG01EA   # a log from td-game --record
tools/oracle/run.sh SCG01EA 30 --dump UNIT 2 400 # a unit's memory in the game, each tick
tools/oracle/run.sh SCG01EA 300 --sounds          # the game's sound and speech events
tools/oracle/compare.py --sounds --ticks 3000 tools/oracle/scenarios/*.INI   # sounds too
```

`--sounds` prints each sound the game plays as `# sound TICK NAME X Y` (the
file name without `.AUD`, and where it comes from in world pixels, -1 for a
reply that comes from nowhere) and each announcement as `# speech TICK NAME`,
from the DLL's event callback. `td-headless run --sounds` prints rustydawn's in
the same form; `compare.py --sounds` checks them tick by tick, setting aside
what rustydawn adds for the classic game (replies the DLL leaves silent, and
the announcement at a mission's end), which it marks `# quiet-reply` and
`# stop-speaking`.

`--dump KIND ID BYTES` prints the first BYTES bytes of one object as the game
holds it (`CNCInternalObjectPointer`: the DLL shares the driver's process), for
seeing what the export leaves out, such as a unit's mission, target,
destination and path. Field offsets aren't known in advance; find them by
their values (a cell target is `0x1000 | cell`, a soldier `0x3000 | id`) and
by when they change. In the DLL used so far: the unit's mission at 56, its
target at 156, its destination at 268, the path from 281, and `PathDelay`
from 290; units are 397 bytes, so a longer dump runs into the next one.

`compare.py` with no scenario names runs the 71 campaign maps and the test maps
in `scenarios/` (see its README). Those small maps each exercise one part of the
game, and are where the logic is checked tick for tick.

`td-headless run SCENARIO TICKS [--objects] [--every N]` prints the same lines
for rustydawn, so the two diff directly. Each tick ends with a line such as

```
tick 0 objects=60 rand=12dbce4a/19 sim_random=0 shroud=97/138/98a64197 digest=798df84b11fcc6ef
```

- `rand=STATE/CALLS`: the C runtime `rand()` behind `Random_Pick`, its state and
  how many times it has been called.
- `sim_random`: the `Sim_Random` table index.
- `shroud=MAPPED/VISIBLE/HASH`: the player's shroud from
  `CNC_Get_Game_State(SHROUD)`, over the playable area plus a one-cell border.
  It gives how many cells are mapped and how many visible, plus an FNV-1a hash
  over each cell's mapped flag, visible flag and shroud-edge piece. `--shroud`
  draws it: `#` mapped, `a`-`l` edge pieces 0-11, `.` neither.
- `digest`: FNV-1a over the object lines.

The driver finds `rand()`, `srand()` and the `Sim_Random` index by their code
bytes and replaces `rand()`/`srand()` with its own identical copy, so it can
report them. Set `ORACLE_TRACE_RAND=1` to print the DLL return addresses of
every `rand()` call, which shows where an extra or missing call comes from.

Object lines look like this:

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
listed.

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
- **Tick 0 already matched, except for helipads.** 56 of the 71 campaign
  scenarios were identical object for object at the first try. The other 15
  differed only by the free aircraft that `BuildingClass::Grand_Opening` puts
  on helipads (26 Orcas, 7 Nod helicopters). In the Remaster, every
  computer-player building is `Revealed` as it is placed
  (`BuildingClass::Unlimbo`). That triggers `Grand_Opening`, which makes the
  aircraft. The player's own helipads get one only once they are revealed to the
  player, so they depend on the shroud. Since Phase 2's first steps all 71
  match, shroud included.
- **Later, the logic.** The test maps in `scenarios/` match for 3,000 ticks
  (200 seconds) with missions, guard timers, building animations and soldiers'
  fidgets ported. Campaign maps still part at tick 2, the first tick of object
  logic, where soldiers start walking and the first shots are fired.
- **One wrinkle.** `CNC_Init` registers `CCLOCAL.MIX` and loads fonts before any
  content directory is set. The driver therefore registers the content folder as
  a mod path first, the only search path the DLL honours at that point.

## Limits, and where it goes next

- **What the tick line sees.** The objects as `CNC_Get_Game_State(LAYERS)`
  exposes them, both random generators and the player's shroud. Missions and
  credits aren't covered yet; other `GAME_STATE_*` requests and the player info
  can add them.
- **Player commands, so far: selecting, guard, stop, scatter, move, click,
  force fire and the sidebar.**
  `--commands` (for both `run.sh` and `td-headless run`) plays a command log,
  one DLL call per command between ticks: `CNC_Select_Object`,
  `CNC_Clear_Object_Selection`, `CNC_Handle_Unit_Request`, and for `move CELL`
  a left click on the middle of the cell (`CNC_Handle_Input` with
  `INPUT_REQUEST_COMMAND_AT_POSITION`; the driver turns the cell into a pixel
  in the map's view); for `click KIND ID` a left click where the object is
  drawn (an attack order, or on the only selected object, an MCV unfolding
  or a transport unloading); `fire CELL` and `fire KIND ID` are the same
  clicks with Ctrl held (`INPUT_REQUEST_SPECIAL_KEYS` before, and let go
  after), the original's force fire. The sidebar's buttons go through
  `CNC_Handle_Sidebar_Request`: `build`, `hold` and `cancel KIND TYPE`,
  `placing building TYPE` (picking up a finished building) and `place
  building TYPE CELL` (setting it down; the driver counts the cell from the
  corner of the map's border, as the DLL does). `repair building ID` and
  `sell building ID` go through `CNC_Handle_Structure_Request`, and `sell
  wall CELL` is a sell click on the middle of the cell (`CNC_Handle_Input`
  with `INPUT_REQUEST_SELL_AT_POSITION`). The first selection of a game plays a voice reply whose pick
  moves `Sim_Random`, so rustydawn keeps that draw too.
- **Single player only.** Campaign maps start through
  `CNC_Start_Instance_Variation`, test maps through `CNC_Start_Custom_Instance`.
  The custom start reads the INI alone, without `Fill_In_Data`, so a test
  map's sidebar fills on the first tick, with an announcement for each entry.
- **The player's buildings must be found.** A building is only on the sidebar
  once the player has discovered it, which takes a unit of theirs in sight of
  it at the start.
- **The player must see something.** The DLL fails the object query when no
  object is listed, so a test map needs at least one object the player can see.
- **One scenario per process.** The DLL keeps static state (e.g. the C `rand()`
  state and a first-update flag) that carries over to the next start in the
  same process.
- **Local only.** It needs the user's install and Wine, so it is not part of CI.

The Vanilla Conquer build originally planned for this was dropped in favour of
the DLL. Vanilla Conquer changes the gameplay code in places (for example,
`Random_Pick` there draws from a different generator), whereas the DLL *is* the
shipped game.
