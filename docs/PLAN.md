# rustydawn: plan (draft 1)

A Rust + Bevy port of the 1995 Westwood RTS *Tiberian Dawn*, built from EA's
GPLv3 source release. It's the successor to OpenConquer (Swift + SDL2, macOS).
GPLv3. **No game assets in the repo, ever.** The player supplies their own
Remastered Collection (Steam) or the freeware 1995 discs. Like OpenConquer, the
public name avoids EA's trademarks.

## Reference sources (`reference/`, gitignored, read-only)

| Path | What it is |
|---|---|
| `CnC_Remastered_Collection/TIBERIANDAWN/` | ~208k lines of C++. The game logic EA shipped as the Remaster's DLL. `DLLInterface.cpp` is already a headless API over the sim. |
| `CnC_Tiberian_Dawn/` | The original DOS/Win95 source (2025 release). Useful for the front end, VQA, menus, and anything the Remaster DLL stubbed out. |
| `OpenConquer/` | Our Swift port. Its file-format parsers, docs/PARITY.md, and test list are a spec we already paid for. |
| *(your install)* `TiberianDawn.dll` | The Remaster's compiled game logic. Run headless under Wine by `tools/oracle`, it is the **oracle** for differential testing (see below). |

## What OpenConquer taught us (the decisions this plan is built on)

1. **Reimplementing and then chasing fidelity is expensive.** OpenConquer's
   CLAUDE.md is a long log of determinism digests that changed each time a
   behaviour was "ported to classic fidelity" after the fact (targeting,
   reinforcements, hovercraft, triggers, ...).
   → **rustydawn ports the simulation's semantics directly from the C++ from
   the start**: the same data layout ideas, the same tick order, the same RNG,
   and the same integer math.
2. **`Double` math blocked multiplayer** (Mac↔Linux drift, ROADMAP Phase 6).
   → **The sim uses integers and fixed point only**, as the original does:
   `COORDINATE` = 32-bit cell+lepton (256 leptons per cell), 64×64 map,
   15 ticks/s, the `Sim_Random` table RNG (RAND.CPP), and integer facing tables.
   Lockstep multiplayer and cross-platform determinism then come for free.
3. **The best rule was "Core never imports SDL"**, with commands as data
   (`PlayerCommand` queue + log → exact replay) and a headless harness.
   → Carry all three over, and have the compiler enforce them through crate
   boundaries.
4. **Asset-free self-tests in CI** caught most regressions.
   → Same approach, plus a stronger one that OpenConquer never had (next section).

## Fidelity model: a verified baseline, then opt-in layers

Goal: play anywhere (Mac, Linux, Windows) **and** always know exactly how
much of the game is still the original. OpenConquer mixed fixes into the
engine as it went, which made that hard to answer. rustydawn keeps three
layers apart:

**Layer 1: the gameplay baseline ("Original 1995").** A direct port of the
rules code, exact wherever that can be checked cheaply. It's proven by three kinds of test, from smallest to largest:
- *Function parity tests.* Pure C++ helpers (coordinate math, facing,
  distance, the RNG, damage modifiers, LCW decode, ...) are compiled from the
  reference source into a test-only library (`cc` crate). Property tests
  then compare the Rust port and the C++ on thousands of random inputs.
- *Behaviour tests.* Small scenarios built in code (a tank crushes infantry,
  a harvester docks, a trigger fires) with the expected results written down.
  They need no game assets, so they run in CI.
- *Oracle diffing.* The real game (next section) checks rustydawn exactly
  where that is cheap: every scenario's opening state, and small purpose-made
  scenarios that exercise one subsystem each (one tank driving a path, one
  turret firing). Whole missions are not required to match tick for tick (see
  "How exact, and where" below).
Every ported function carries a `// port: TECHNO.CPP TechnoClass::Fire_At`
tag. A tool reads the tags and generates `docs/PARITY.md`, a ledger listing
each C++ function as *not started / ported / unit-tested / oracle-verified*.
The ledger is generated, so it can't go stale.

**Layer 2: the presentation baseline.** Decoders are checked against golden
images and sounds (a SHP frame must match the reference pixels byte for byte),
and the renderer against screenshot tests at a given tick. Presentation
changes never touch the sim, so things like a resizable window, zoom, HD art,
modern cursors and the modern sidebar are always safe, even under Original
1995 gameplay. The one exception is visible area, since more vision is an
advantage. It gets a "classic viewport" option so purists can keep 1995 sight
lines.

Classic art comes first, because it can be checked against the original's
drawing code; Remastered HD art has no source to check against, so it is an
opt-in layer. To keep that door open, drawing is split in two (decided
2026-12-09): what to draw and where (`td_sim::sprites`: each object's shapes,
frames, positions, house colours and how they blend, from the original's
`Draw_It` functions), and the painter that supplies the pixels. The classic
painter composites palette indices on the CPU, because the original's shadows
and the shroud's edges look up what is already beneath them through
translucency tables, which plain RGBA sprites can't reproduce exactly. It
stays as the exact reference (td-headless, and `--classic-drawing` in the
game). The game's own painter is Bevy's (decided 2026-12-11): the ground in
chunks the classic painter draws, everything else as sprites, the shadows and
the shroud's edges translucent, as dark as the tables make them on average.
An HD painter would take the same list, and would need translucent shadows
anyway. Things glide between ticks by default (the user's choice, also
2026-12-11), with `--stepped` for the original's movement; the sim is the
same either way. The split also makes room for bigger presentation work later
(large screens, new animations, effects), none of which touches the sim.

Controls split the same way (decided 2026-12-10). What a command *means* stays
original, because it shapes how the game plays: a left click selects or
moves, a band selects, the cursor shows what a click would do, units answer.
*How the player aims it* is presentation, and is built for a modern screen
with the original as the reference, not copied literally: scrolling, zoom,
window size, how far the mouse may wobble before a click becomes a drag, how
wide the scrolling edge is. The original's numbers there came from 1995
hardware (a 320x200 screen the mouse couldn't leave, a scroll speed set by
the CPU). A "classic controls" option can come later if it's wanted.

**Layer 3: enhancements.** Each enhancement is a named, documented `Feature`
(rally points, patrols, queued waypoints, smarter pathfinding, AI anti-exploit
fixes, veterancy, ...). The rules for features:
- The sim gets an immutable `Rules { features: FeatureSet, .. }` when a game
  starts. A gameplay feature is part of the game's identity: it's recorded in
  saves and replays, and in multiplayer every player must agree on it.
- Code branches only through `rules.has(Feature::RallyPoints)`, so a single
  grep finds every place a feature touches.
- **CI rule: with every feature off, the baseline's digests must not change**
  (rustydawn's own replays, and the oracle results where they apply). So no
  enhancement can quietly alter the original game.
- Each feature has its own tests that pin down what it changes when it's on.
- Settings screen: presets (**Original 1995**, **Enhanced**, **Custom**) and a
  per-feature toggle list, with a one-line description of each and a badge
  that says whether it's presentation-only or changes gameplay.

**Who decides what: the rule for new orders (decided 2026-12-12).** Units
decide how to carry out an order; the commander decides where, when and with
whom.
- A unit reacts to what's near it: it shoots back, takes cover, and goes back
  to its post after a chase. It never overrules an order.
- An order is one clear intent, carried out sensibly: attack-move, formation,
  guard, patrol.
- The plan is the commander's, a player or a brain: splitting the army,
  choosing the side, picking the moment. So there's no key for a pincer: the
  brains do it with orders a player has too, and a player can learn it.
- Between the two, such as the badly hurt drawing back: an order switched on
  for chosen units, never something they do unasked.

## The big new idea: differential testing against the original

The Remaster's own `TiberianDawn.dll` exports a headless API
(`DLLInterface.cpp`). `tools/oracle` loads it from the user's install under Wine,
starts a scenario, steps it tick by tick and dumps a per-tick **state digest**
(objects, positions, health, facing). The same scenario and command log run
through both engines and are diffed tick by tick. Fidelity stops being a
judgement call: the first tick where the digests differ points straight at the
bug. Step 2.4 proved this works; see `tools/oracle/README.md`.

### How exact, and where (decided 2026-12-08)

The original's randomness is deterministic, so exact tick-for-tick matching is
possible, and the opening state of all 71 campaign scenarios does match. But one
difference anywhere (say, one extra `rand()` call in an idle animation) shifts
everything after it. Requiring whole missions to match would mean fixing every
divergence strictly in order, and porting incidental details (scan orders,
unused random calls) only to keep the comparison alive. That cost grows with the
game. So:

- **Exact, and kept as regression tests:** data tables, scenario loading and
  the opening state, and subsystems checked one at a time in small oracle
  scenarios, where a divergence only blocks that subsystem.
- **Diagnostic, not a gate:** whole-mission lockstep. When something looks
  wrong, the oracle still finds the first tick where the two engines part.
  Divergence hunts are time-boxed; ones not closed are written down.
- **Behaviour, for whole missions:** missions can be won, the AI builds and
  attacks sensibly, timings (a harvester's round trip, build times) are close
  to the original's. Unit tests cover each module.
- **Strict:** rustydawn's own determinism (same inputs, same game, on every
  platform), which replays and multiplayer depend on. That one is cheap and
  stays in CI.

## Architecture

```
crates/
  td-formats   pure parsers: MIX, PAL, SHP, ICN/TMP, CPS, WSA, FNT, AUD, VQA,
               INI, BIN maps; later Remastered MEG/TGA/DDS/XML. No deps on the
               rest. Fuzzable.
  td-data      type tables (UDATA/IDATA/BDATA/AADATA/CDATA/weapons/warheads),
               ported from the C++ *DATA.CPP files, with rule overrides from
               INI/RON for modding.
  td-sim       the deterministic simulation. NO Bevy, NO floats, NO HashMap
               iteration in tick paths, NO system RNG. Plain Rust: object
               arenas with stable indices (like the original's HEAP/TARGET
               handles), a single `tick(&mut World, &[Command])`.
  td-headless  CLI: run N ticks → digest, replay, determinism check, the
               differential harness, and asset dump tools (mix ls, shp→png).
  td-game      the Bevy app: renders sim state, input → Command, sidebar/UI,
               audio, movies, menus. Steps the sim from FixedUpdate at 15 Hz
               and interpolates the render between ticks.
```

**Why the sim isn't written in Bevy ECS.** The original is ordered OOP
(`ObjectClass → TechnoClass → FootClass → UnitClass`), and its behaviour depends
on iteration order: RNG draws happen in object-list order. Bevy's scheduling and
query order aren't built to preserve that. Keeping the sim as a plain crate gets
us exact ordering, trivial headless runs, and differential testing. Bevy does
what it's good at: rendering, input, audio, UI, asset hot-reload, and windowing
(mac/linux/windows, and possibly WASM later). Each tick, a sync system mirrors
sim objects to Bevy entities (spawn, despawn, transform, sprite frame).

The class hierarchy maps to Rust as: one `Object` struct with a
`kind: ObjectKind { Unit(..), Infantry(..), Building(..), Aircraft(..), Bullet(..), Anim(..) }`
enum, with the shared Techno/Foot fields kept in embedded structs. Virtual
dispatch becomes a `match`. Raw pointers between objects become typed indices
(`ObjId` + generation), which also makes save/load straightforward.

## Phases (each one ends in something you can see or run)

**Phase 0: skeleton** *(first session)*
- `git init`, a cargo workspace with the five crates, GPLv3, and a `.gitignore`
  that excludes `reference/` and any asset folders.
- Data-dir discovery (env var → config → platform default), plus a locator for
  the Remastered install (native Steam, Proton prefix, or a manual path).
- CI: fmt, clippy, and asset-free tests.

**Phase 1: assets in, pixels out**
- 1.1 MIX reader (TD MIX headers are unencrypted; the ID is the Westwood CRC of
  the filename) and `td-headless mix ls/extract`.
- 1.2 PAL + SHP (LCW/XOR-delta codecs) → PNG dump. Golden-image tests against
  OpenConquer's output.
- 1.3 ICN/TMP terrain templates, theater palettes, scenario INI + BIN map.
- 1.4 **Milestone:** a Bevy window that shows SCG01EA's terrain, overlay, and
  placed structures and units (static), with pan/zoom.

**Phase 2: the sim's spine**
- 2.1 Fixed-point coordinates, facing/direction tables, RNG, cell map, and the
  object arena, ported from COORD.CPP/CELL.CPP/RAND.CPP/CONST.CPP.
- 2.2 Type tables in `td-data`.
- 2.3 Tick loop in original order (the `Main_Loop` / `Logic.AI()` / layer
  order), state digest, `--determinism`, and command log replay.
- 2.4 **Oracle spike** (done): run the real game headless, dump a digest, and diff
  it against the port. This decides how much the plan can lean on differential
  testing.

**Phase 3: things move**
- Movement and pathing (DRIVE/FOOT/FINDPATH/INFANTRY subcells), selection, move
  orders, the cursor. The Bevy render interpolates between 15 Hz ticks.

**Phase 4: things fight and get built**
- Combat (TECHNO/BULLET/COMBAT, warheads), economy (harvesting, refinery,
  silos), production (FACTORY/QUEUE), and the sidebar.

**Phase 5: a real mission**
- Triggers, teams, team types, reinforcements, house AI, win/lose.
- **Milestone:** SCG01EA is playable start to finish, a scripted command log
  wins it in both engines, and the subsystem oracle scenarios all match.

**Phase 6: the campaign and its presentation**
- Audio (AUD), music, voices, VQA movies, briefing, score screen, map select,
  save/load, then the Remastered HD sprites as an optional layer.

**Later:** lockstep multiplayer (cheap, because the sim is deterministic from day
one), skirmish, a mission editor, and a web build where the user picks their
own asset files.

**Phase 7: enhancements**, one feature at a time, behind toggles: resizable
window and zoom (presentation; can arrive early), then rally points, waypoint
queues, patrols, pathfinding, AI fixes, ...

Ideas beyond these (HD art, shaders and lighting, 3D models, bigger maps)
are parked in `docs/IDEAS.md` until one is taken up.

## Decisions so far (2026-12-08)

- Targets: Mac, Linux and Windows, developed on Linux. Mac must stay easy to
  build and play.
- Fidelity: a faithful baseline first, exact where it can be checked cheaply
  (see "How exact, and where"), then enhancements only as opt-in layers (see
  the fidelity model above).
- Assets: the Steam Remastered Collection on this machine (snap Steam with
  Proton): `~/snap/steam/common/.local/share/Steam/steamapps/common/CnCRemastered`.

## Progress

- **2026-12-08: Phase 0 done; Phase 1.1 (MIX) done.**
  - Workspace, CI (Linux/macOS/Windows) and EA's GPLv3 license are in place.
  - The MIX reader parses all 43 classic TD archives from the Steam install.
  - The filename hash is a port of MiscAsm.cpp `Calculate_CRC`. It's verified
    by finding known files and by a model of the assembly.
  - Real archives store their index in signed-id order, which confirms the
    `compfunc` port.
  - `td-headless mix list` names 1,683 entries using a list that
    `tools/gen_names.py` derives from the C++.
  - Real-data tests run when `RUSTYDAWN_TD_DATA` points at
    `.../CnCRemastered/Data/CNCDATA/TIBERIAN_DAWN`.
- **2026-12-08: Phase 1.2 (PAL + SHP) done.**
  - LCW and XOR-delta are ports of the game's actual assembly (DrawMisc.cpp),
    not the C versions. They match exactly on well-formed data; on malformed
    data they return an error where the original would read or write out of
    bounds.
  - `Shp::build_frame` ports KEYFRAME.CPP `Build_Frame`, including its
    7-offset reload while walking delta chains.
  - All 615 keyframe shapes on both discs decode (16,101 frames, 0 failures).
    The largest frame is 15,360 pixels, so the original's 16-bit `buffsize`
    never wraps.
  - Frames were checked by eye (HTNK, E1, FACT), and the real-data tests pin
    FNV-1a checksums of every frame of E1, HTNK and FACT.
  - `td-headless shp info|png|check`.
  - Not yet handled: the cursor shapes (MOUSE.SHP, `Extract_Shape` format)
    and terrain templates (theater .TEM/.DES/.WIN icon sets, Phase 1.3).
- **2026-12-08: Phase 1.3 (terrain templates + map) done.**
  - `td-data` gained `LandType`, `Theater` and the 216-entry template table. The
    table is generated from CDATA.CPP by `tools/gen_templates.py`, which
    cross-checks the enum order, `Pointers[]` and each object's own type.
  - `td-formats` gained:
    - `IconSet`, from the IControl_Type layout plus `Init_Stamps`/`Draw_Stamp`
      lookup semantics;
    - `Profile`, a port of WWGetPrivateProfileString with its quirks: the
      case-sensitive first character, `\r`-terminated values, and no comment
      syntax.
  - `td-sim::map`: `read_binary` ports MapClass::Read_Binary, including the
    invalid-icon fix-up and Add_CRC. Also `[MAP]` bounds and theater with the
    original's defaults, and Clear_Icon.
  - New crate `td-assets`: archive search, `TheaterArt`, scenario map loading
    and a reference terrain renderer, shared by the tools and (soon) the game.
  - Results: all 98 scenario maps on CD1 load. Templates that CDATA.CPP lists
    but the archives lack (P08.DES; P15/B4/B5/B6.TEM) get no art, as in the
    original. SCG01EA renders correctly; its map CRC and rendered terrain are
    pinned in tests.
  - `td-headless map png|check`.
  - Next (Phase 1.4): trees ([TERRAIN]), overlay ([OVERLAY]: Tiberium, walls),
    smudges, then structures and units, then the same picture in a Bevy window.
- **2026-12-08: Phase 1.4a (ground layer: trees, overlay, smudges) done.**
  - `td-data` gained the overlay (30), smudge (15) and terrain (32) tables,
    generated from ODATA/SDATA/TDATA.CPP by `tools/gen_{overlays,smudges,terrains}.py`
    with the same cross-checks as the templates. Also `ArmorType` and
    `LandType::is_buildable` (the Ground[] table's Build column).
  - `td-formats` gained `Profile::entries` (the key-list mode of
    WWGetPrivateProfileString), `strtok`, and `fading`: a byte-exact port of
    Conquer_Build_Fading_Table and the translucent tables. The Remastered data has
    no `.MRF` files, so the shadow table is rebuilt from the palette at load, using
    the same code that originally generated those files.
  - `td-sim` gained:
    - `coord` (Cell_Coord, Coord_Cell, Coord_Add, Distance, Spot_Index,
      Lepton_To_Pixel);
    - `random::CrtRand` (MSVC `rand()` + IRandom), for the cosmetic C runtime
      choices only, always explicitly seeded;
    - `Cell` now carries land, overlay, smudge and terrain occupancy, with
      Recalc_Attributes (Read_Binary now calls it, as the original does),
      Wall_Update, Tiberium_Adjust and Overpass;
    - `terrain`, `overlay` and `smudge` loaders that port each Read_INI and
      Mark(MARK_DOWN) under scenario-load rules (Is_Generally_Clear always true),
      and the ground layer's Sorted_Add order.
  - Quirks kept: overlay accepts cell 4032 (the bottom row's first cell); every
    scenario crater becomes CR1, and a CR2–CR6 entry loses its frame; Tiberium
    density depends on the order cells were listed, except inside the playable
    area, where Overpass recounts it; overlay outside the playable area keeps the
    INI's Tiberium type.
  - Not ported (not used by any shipped scenario): concrete (Concrete_Calc), which
    fails loudly if met; terrain triggers and bib ownership wait for those systems.
  - Results: all 98 scenarios load with their ground objects. SCG01EA's object
    counts, tree draw order and rendered map are pinned, and a test checks the
    Tiberium seed changes only Tiberium art. `td-headless map png` draws the full
    ground layer and takes `--seed`.
  - Next: 1.4b, the map in a Bevy window (pan, zoom, resizable); 1.4c,
    structures and units with house colours.
- **2026-12-08: Phase 1.4b (map in a Bevy window) done.**
  - `td-game` is a map viewer for now: `cargo run -p td-game -- SCG01EA`. It loads
    the scenario through `td-assets` before opening the window (bad paths are a
    plain error), renders the ground layer with the reference renderer, and shows
    the playable area as one texture with nearest-neighbour sampling.
  - The window is resizable. Pan with the arrow keys, WASD or a right/middle drag;
    zoom with the wheel (anchored on the cursor) or `+`/`-`, in fixed steps from
    0.5× to 8×; `0` resets to 2×. The view stays over the map and its edge snaps
    to whole screen pixels. The camera math is unit-tested.
  - `--screenshot PATH` saves the window and quits. It waits 1.5 s, because frame
    counts alone gave black captures while the compositor was still showing the
    window. A 2× screenshot of SCG01EA is pixel-identical to the headless render
    upscaled 2×.
  - This viewer isn't the original screen. The faithful tactical view (fixed
    size, 1:1, with the sidebar) comes with the UI phase; resizing and zooming then
    become opt-in presentation features.
  - Next: 1.4c, structures, units and infantry with house colours (BDATA/UDATA/
    IDATA tables, remap tables, the ground-layer draw).
- **2026-12-08: Phase 1.4c (buildings, units and infantry) done.**
  - `td-data` gained the building (65), unit (22) and infantry (20) tables,
    generated from BDATA/UDATA/IDATA.CPP by `tools/gen_{buildings,units,infantry}.py`
    with shared helpers in `tools/cpp_source.py`. The helpers resolve the source's
    `#ifdef`s from an explicit table (ADVANCED, PETROGLYPH_EXAMPLE_MOD, OBSOLETE and
    `cuts` off; PATCH on) and fail on any other. Source quirks worth knowing:
    - a building's real full strength is twice its listed STRNTH;
    - UNIT_MSAM is named "MLRS" in scenarios and UNIT_MLRS "MSAM";
    - the infantry stand-ready overrides sit under `#ifdef cuts`, so they're
      compiled out.
  - `td-sim` gained:
    - `house` (houses and the colour remap tables);
    - `dir` (Dir_Facing, Facing32, BodyShape, HumanShape);
    - `fixed` (Fixed_To_Cardinal, Cardinal_To_Fixed);
    - `layer` (the ground layer now holds every kind of object; `terrain` uses it);
    - `scenario` (player house, mission number and variant);
    - `unit`, `infantry` and `building`, each ported from its Read_INI and
      Unlimbo.
  - Placement details, as the original does them while a scenario loads:
    - units snap to the eight compass points, and the gunboat faces west;
    - soldiers take their requested spot in the cell, even if it's already taken;
    - a building whose footprint or bib leaves the playable area isn't placed,
      except the construction yard;
    - bibs go down as smudges before the [SMUDGE] section is read;
    - walls listed as buildings become wall overlays;
    - a cloaking unit placed off the playable area starts cloaked, so it isn't
      drawn;
    - two one-mission rules: C7 becomes C5 in GDI 8B, and Chan isn't placed in
      Nod 10A.
  - `sprites` picks each object's frames the way the Draw_It functions do, for the
    state right after loading, before any game logic runs:
    - buildings: damage frames, turret facing, the SAM site underground, the
      weapons factory's door;
    - vehicles: body and turret facings, turret offsets, the radar dish, the
      gunboat's wake, the dinosaurs' eight facings;
    - infantry: the stand-ready pose.
  - The renderer draws the ground layer in sort order with house colours and
    shadows. Where both apply, the shadow is looked up first and the house
    colours are applied to the result, as the original does
    (Single_Line_Ghost_Fading). Nod's buildings, MCV and harvester are red and
    its other vehicles and infantry blue-grey, as in the original single-player
    game.
  - All 98 scenarios load: 1,081 vehicles, 2,289 infantry and 2,337 buildings in
    all. SCG01EA's objects and render are pinned. Each theater lacks only the
    other climates' civilian buildings, as in the original data.
  - Not yet: missions, triggers, cell occupancy, house bookkeeping (power,
    factories, credits), aircraft (no scenario places any), the selection box and
    health bars, animation, and the Jurassic missions' colours.
  - Fixed in `td-game`: `--screenshot` treated an existing file as the new
    screenshot and quit before saving. It now deletes the old file first. The
    SCG01EA window is still pixel-identical to the reference render, objects
    included.
  - This completes the Phase 1 milestone: SCG01EA's terrain, overlay, buildings
    and units, static, in a Bevy window with pan and zoom.
  - Next: Phase 2. Parts of 2.1 and 2.2 already landed in Phase 1 (coordinates,
    facing tables, the type tables). Still to do: the cell map as live state, the
    object arena, the synchronised random table, the tick loop, the state digest
    and the oracle spike.
- **Phase 2.4, the oracle spike (2026-12-08):**
  - The oracle is the Remaster's own `TiberianDawn.dll`, not Vanilla Conquer.
    Vanilla Conquer builds headless on Linux, but it changes gameplay code in
    places (e.g. `Random_Pick` uses a different generator); the DLL is the
    shipped game.
  - `tools/oracle/driver.c` is a 32-bit Windows program built with MinGW. It
    loads the DLL from the user's install, starts a campaign scenario through
    `CNC_Start_Instance_Variation`, steps `CNC_Advance_Instance` and prints the
    objects from `CNC_Get_Game_State(LAYERS)` with an FNV digest per tick.
    `run.sh` runs it under Steam's Proton Wine. Nothing from the game enters
    the repository.
  - Proven:
    - Two runs give identical digests for 1,500 ticks of SCG01EA.
    - The digests don't depend on the wall clock (the clock imports are faked
      anyway).
    - Reading the state doesn't perturb the sim.
    - A scenario run takes about 1.5 s.
    - In those 1,500 ticks the real mission plays out: the gunboat destroys two
      Nod turrets and reinforcements arrive. Phase 5's SCG01EA milestone now has
      a concrete target.
  - `td-headless map objects` prints our loaded scenario in the oracle's format,
    and `map list --campaign` lists the campaign scenarios.
    `tools/oracle/compare_tick0.sh` diffs the two for every campaign scenario.
  - Result: 56 of 71 scenarios match the real game at tick 0, object for object
    (order, heap IDs, owners, coordinates, strength, body frame). The other 15
    differ only by the free Orcas and Nod helicopters that
    `BuildingClass::Grand_Opening` puts on helipads when the Remaster reveals the
    pad during loading. That needs aircraft and map visibility, which are Phase 2
    work.
  - Limits:
    - The digest lacks missions, the RNG index and credits.
    - Player commands (`CNC_Handle_*`) aren't driven yet.
    - It needs the user's install, so it stays out of CI.
- **Phase 2, first chunk (2026-12-08): the world, the heaps and the tick:**
  - The oracle now also reports both random generators. It finds the DLL's
    `rand()`/`srand()` and the `Sim_Random` index by their code bytes and swaps
    in an identical `rand()` that it can read. In Tiberian Dawn `Random_Pick`
    *is* `rand()` (via `IRandom`), so this is the main gameplay generator.
    `ORACLE_TRACE_RAND=1` prints where each call comes from.
  - That found the first hidden state: every vehicle, soldier and building rolls
    `rand()` in its constructor (TechnoClass's lemon check, always 0%), even ones
    that are deleted again (walls, unplaceable buildings, SCB10EA's Chan).
  - `td-sim` gained:
    - `heap`: TFixedIHeapClass. The lowest free slot is the object's ID, and
      iteration is in allocation order.
    - `world::World`: cells, heaps, ground layer, both generators and the frame
      counter. `World::load` follows Read_Scenario_Ini. `World::tick` follows
      `CNC_Advance_Instance` (one bubble pass of the ground layer, then
      `Logic.AI` except on the first update, then `Frame++`); the logic itself
      is still empty.
    - `random::SimRandom`: RAND.CPP's table.
  - `td-headless run SCENARIO TICKS [--objects] [--every N] [--determinism]`
    prints the oracle's format. `tools/oracle/compare.py` reports each
    scenario's first differing tick.
  - Result: 56 of 71 campaign scenarios matched the real game through tick 1,
    `rand()` state included. That covers every lemon roll and every Tiberium art
    pick, hundreds of `rand()` calls per map. The other 15 lacked the helipads'
    free aircraft, whose constructors also roll.
  - Then the shroud and the helipads:
    - The oracle's tick line now includes the player's shroud
      (`CNC_Get_Game_State(SHROUD)`: mapped and visible counts plus a hash), and
      `--shroud` draws it.
    - `td-data` gained the aircraft table (`tools/gen_aircraft.py`) and the
      sight ranges of vehicles and buildings.
    - `td-sim` gained:
      - Cell occupier lists (`ObjectClass::Next`).
      - Per-house mapped and visible masks.
      - `shroud`: `Place_Down`/`Occupy_Down`, `Cell_Techno`,
        `TechnoClass`/`BuildingClass::Revealed`, each class's `Look`,
        `Sight_From`, `Map_Cell` and `Cell_Shadow`.
      - `Grand_Opening`'s helipad aircraft (`aircraft`).
    - Every scenario object is now placed the way `Unlimbo` does it: into its
      cells, onto the layer, then revealed. The player's units look around,
      which maps cells and reveals what stands in them, the player's own
      helipads included.
    - Result: all 71 campaign scenarios match the real game through tick 1:
      objects, both generators and the shroud. Tick 2 is the first tick that
      runs the object logic.
  - Not ported, noted where they belong: triggers sprung by discovery, a
    computer house's ambushers turning to hunt when revealed, power, and the
    Jurassic missions' "act like" house.
  - Then the object logic began:
    - The oracle and `td-headless` also run scenario files from disk
      (`CNC_Start_Custom_Instance`), so `tools/oracle/scenarios/` holds small
      test maps written for rustydawn. A map without a BIN file is clear ground.
    - `td-data` gained the vehicles', aircraft's and buildings' weapons.
    - `td-sim` gained:
      - `mission`: MissionClass (current, suspended and queued missions, the
        status, and the countdown timer behind each mission's wake-ups).
      - `logic`: the Logic list (every thinking object in placement order),
        `LogicClass::AI`, `MissionClass::AI`, and the guard missions of
        vehicles, soldiers, parked aircraft and buildings, each class's
        `Enter_Idle_Mode` at placement, and the scenario's missions.
      - `stage`: StageClass. Buildings now play their animations
        (`Begin_Mode`, the loop in `BuildingClass::AI`, and the game speed's
        `Normalize_Delay`); the frame drawn is the animation's.
    - A guard mission wakes every 15 to 19 ticks. `Random_Pick(0, 4)` masks
      with 7 and draws again past 4, so a wake-up costs one or two `rand()`
      calls.
    - Soldiers then gained their animations: `Doing` and its stage,
      `MasterDoControls`, `Do_Action`, the end-of-animation return to standing
      and `Random_Animate`'s fidgets (salutes, gestures, idles and turning to
      look about). `td-data` gained infantry weapons and `IsFraidyCat`.
    - Result: the four test maps (two tanks; tanks with the player's helipad,
      an armed and an unarmed building and power plants; the computer's
      helicopter on its pad; soldiers of both sides fidgeting) match the real
      game for 3,000 ticks. Campaign maps part at tick 2, where soldiers start
      walking and the first shots are fired.
    - Not ported, each noted where it belongs: target acquisition (nothing is
      ever found), every mission besides guard, movement (computer civilians
      wandering off included), fear, flying aircraft, the house AI (power
      damage included) and the trees' logic.
    - Then the command log (the rest of 2.3):
      - `td_sim::command`: the player's commands (select, clear, guard, stop,
        scatter), the requests the Remaster's interface makes of the DLL. They
        become events (`MEGAMISSION`, `IDLE`, `SCATTER`), queued with the
        frame and carried out at the end of the next tick's logic, as
        `Queue_AI` does. `World::tick` takes the tick's commands.
      - A `CommandLog` is a text file of `TICKS COMMAND` lines.
        `td-headless run --commands` and the oracle driver's `--commands` play
        the same log; `compare.py` picks up a test map's `NAME.CMD`.
      - Also ported: targets (`TarCom`, `NavCom`, `ArchiveTarget`), guard
        area, `EventClass::Execute` for those events, and vehicles and
        aircraft starting queued missions.
      - Found on the way: selecting draws `Sim_Random` for the voice reply,
        but only the game's first selection (the DLL then turns voices off).
        `Sim_Random` only ever picks sounds and music, so it never changes how
        a game plays out.
      - Result: `ORDERS.INI` with its log matches the real game for 3,000
        ticks, as do the other four test maps.
- **Phase 3, first slice (2026-12-08): move orders and soldiers walking:**
  - Commands: `move CELL`, a left click on the middle of a cell. The oracle
    driver sends it as `CNC_Handle_Input` (`INPUT_REQUEST_COMMAND_AT_POSITION`)
    at the cell's pixel in the map's view. Ported:
    - the click (`Best_Object_With_Action`, `Mouse_Left_Release`);
    - a soldier's `What_Action` (move or go-as-near-as-you-can);
    - `Active_Click_With`, `Player_Assign_Mission` and `Response_Move` (one
      `Sim_Random` draw for the first object only);
    - the `ANIMATION` event that puts the move flash where the order lands.
  - Animations (`td_sim::anim`, from `tools/gen_anims.py`): `AnimClass` far
    enough for the move flash (ground layer, stages, loops, chaining).
  - Pathfinding (`td_sim::path`): `Find_Path`, `Follow_Edge`,
    `Register_Cell`, `Unravel_Loop` and `Optimize_Moves`, line for line.
  - Soldiers walking (`td_sim::foot`):
    - `Can_Enter_Cell`, spots and occupy bits, `Closest_Free_Spot`, `Mark`;
    - `Start_Driver`, `Stop_Driver`, `Basic_Path` (including its quirk of
      copying the best path but with the last search's length);
    - the movement half of `InfantryClass::AI`, `Per_Cell_Process` (look,
      lock, reveal), `Mission_Move`, `Assign_Destination`,
      `Enter_Idle_Mode`;
    - the direction maths from the assembly (`Desired_Facing256`,
      `Desired_Facing8`, `Coord_Move`), and house alliances.
  - Drawing: the Remaster holds a soldier's walk pose for two frames after it
    stops if it still has a path.
  - Found on the way: `Target_Something_Nearby` assigns whatever it finds,
    even nothing, and a soldier's `Assign_Target` always clears its path. So
    a soldier stopped mid-step forgets the rest of its path once its guard
    mission next wakes, which is what decides its pose when it stops.
  - Result: `WALK.INI` with `WALK.CMD` matches the real game for 3,000 ticks,
    as do the other five test maps. The command log covers:
    - a rifleman walking round a line of trees and back;
    - two soldiers sent to one cell;
    - two sent onto a power plant;
    - a civilian stopped partway.
  - Not ported yet: vehicles and aircraft moving, crawling, fear and
    scattering, and clicks on objects.
  - Next: vehicles moving (DRIVE.CPP: tracks, turning, speed).
- **Phase 3, second slice (2026-12-08): vehicles driving:**
  - Data:
    - `tools/gen_tracks.py` generates the driving tracks from DRIVE.CPP: 13
      raw tracks, `RawTracks[]` and `TrackControl[]`. Offsets keep the 32-bit
      value C computes, whose `XYP_COORD` lets a negative x borrow from y.
    - `gen_units.py` adds each vehicle's speed type, top speed, turn rate,
      turret lock and crushability.
    - `td-data` gained `CONST.CPP Ground[]`'s speed per kind of ground.
  - `td_sim::dir::Facing`: `FacingClass` (current and desired direction,
    `Rotation_Adjust`).
  - `td_sim::foot::Foot`: the movement state soldiers and vehicles share.
    The path search (`Basic_Path`), `Mark`, `Mission_Move` and the shared
    per-cell processing now serve both.
  - `td_sim::drive`, ported:
    - `Can_Enter_Cell`, `Start_Driver`/`Stop_Driver` and `Mark_Track` (which
      reserves the cells ahead);
    - `Assign_Destination` (sets off at once), `Start_Of_Move` (path, turn
      on the spot, pick the track);
    - `While_Moving`: one track step per 10 leptons, including switching
      onto a corner track part way along;
    - `Smooth_Turn`, `Per_Cell_Process`, `DriveClass::AI`;
    - the turret (`TurretClass::AI`), vehicles' `Mission_Move`, and
      clicking with vehicles selected (harvesters on Tiberium get a harvest
      order).
  - A vehicle's turn now runs in the original's order: take up orders,
    mission, drive, turret, take up orders again.
  - Result: `DRIVE.INI` with `DRIVE.CMD` matches the real game for 3,000
    ticks, as do the other six test maps. It covers:
    - a tank turning round and driving round trees and back;
    - a jeep turned back mid-drive;
    - a mammoth tank stopped mid-drive;
    - an MCV driving a diagonal.

    It uses straight, diagonal and corner tracks in several mirrorings, and
    eight switches onto corners. The 90-degree corner track isn't used.
  - The campaign maps still part at tick 2. What they do there needs combat
    (the first shots), harvesting, and reinforcements and teams (hovercraft
    and transports arriving).
  - Not ported yet:
    - vehicles asking friends in the way to move (`Incoming`), and crushing
      soldiers;
    - attacking what blocks the way;
    - docking and the repair bay (since done, 2026-12-12), MCV deploying;
    - the hovercraft and gunboat, the dinosaurs' walk;
    - stealth tanks;
    - the render's sub-step interpolation (`SimLeptonX`/`Y`).
  - Next: Phase 4 starts with combat (targets, firing, bullets, damage),
    which the campaign maps need at tick 2.
- **Phase 4, first slice (2026-12-08): soldiers fighting with rifles:**
  - Data: `tools/gen_weapons.py` generates `td_data::{WEAPONS, WARHEADS,
    BULLETS}` from CONST.CPP and BBDATA.CPP. The vehicle, building, aircraft
    and infantry generators add what targeting needs (risk, reward, legal
    target, two-shooter; soldiers' launch frames and capture flag).
  - `td_sim::bullet`: projectiles (`BulletClass` with `FlyClass` and
    `FuseClass`): firing, inaccuracy, arcing and dropping, homing, smoke
    trails, the fuse, and the explosion with its animation.
  - `td_sim::combat`, ported:
    - choosing targets: `Greatest_Threat` (its ring scan keeps the last
      target found, not the best, as the original does), `Evaluate_Object`,
      `Evaluate_Cell`, `Target_Something_Nearby`, `Threat_Range`;
    - range: `Weapon_Range`, all three `In_Range`s (reciprocal for two of a
      kind), `Fire_Coord`, buildings' `Target_Coord`;
    - firing: `Can_Fire`, `Fire_At` (reload, ammunition, muzzle flash, and
      the player seeing where an unseen shot came from);
    - damage: `Modify_Damage`, `Explosion_Damage`, `Take_Damage` for
      objects, technos and foot (a near miss doing no damage still makes a
      computer soldier hunt the shooter), `Record_The_Kill`;
    - letting go of the dead: `Detach_All`, every class's `Detach`, `Stun`,
      `Override_Mission` and `Restore_Mission`.
  - Soldiers: `InfantryClass::AI`'s firing, fear (lying down, getting up,
    crawling at half speed), death animations and removal, celebrating a
    kill; `Take_Damage`, `Scatter`, `Do_Action`'s side effects; the attack
    and hunt missions, `Approach_Target`, guard area with weapon ranges,
    stopping short once the target is in range, and attacking an enemy in
    the way.
  - Display layers: animations above the ground go in the air layer and
    projectiles in the top layer, listed after the ground layer as the
    oracle does. Muzzle flashes stick to the shooter.
  - Result: `FIGHT.INI` (two riflemen a side) matches the real game for
    3,000 ticks, as do the other seven test maps. One campaign map,
    SCJ03EA, matches for 300 ticks, as before; SCB01EA now parts at tick
    92, SCB04EB at 143 and SCB10EA at 3 (all at tick 2 before).
  - Not ported yet:
    - vehicles, buildings and aircraft choosing targets and firing (they
      take damage, but aren't destroyed);
    - grenades' warnings to the cell they land in, the flamethrower's,
      grenadier's and chem warrior's deaths, fire and scorch marks;
    - trees and walls taking damage, Tiberium thinned by blasts;
    - house statistics, triggers sprung by attacks, teams, cloaking.
  - Next: grenadiers, bazookas and flamethrowers (the campaign maps reach
    both grenades and flamethrowers within 300 ticks), then vehicles and
    buildings firing.
- **Phase 4, second slice (2026-12-08): grenadiers, bazookas and
  flamethrowers:**
  - Grenadiers: a grenade warns the cell it will land in
    (`CellClass::Incoming`), so the computer's soldiers there run; a
    grenadier blows up as he dies. A blast set off inside another
    (`IsToDamage`) passes over those the first hasn't reached yet.
  - Flamethrowers: the extra 5 damage a hit on one does, napalm when one
    dies, and fire stuck to whatever burns, doing damage each frame
    (`AnimClass::AI`'s `Accum`).
  - `AnimClass::Middle`: scorch marks, craters (which thin Tiberium), the
    small fires and smoke ahead of a flame, napalm spreading fire, and a big
    fire leaving a small one. Runtime smudges go only on free ground
    (`Is_Generally_Clear`); bibs now record their owner.
  - The Remaster's stand-in animations (`VirtualAnim`): fires play an
    invisible twin, which the Remaster draws in their place and which keeps
    a finished fire waiting; the headless output lists them as the oracle
    does.
  - Blasts thin Tiberium and knock walls down a level at a time
    (`Reduce_Wall`); a fallen wall's neighbours reconnect.
  - Trees: damage, catching fire (two burn animations stuck to the tree),
    the fire going out (`Fire_Out`), crumbling frame by frame, and removal.
    The headless output gives their strength and frame.
  - Fixed: the animation numbers for the drop zone smoke and the temple
    door were wrong (a test now checks each one against the table).
  - Result: `GRENADE.INI`, `FLAME.INI` and `TREES.INI` match the real game
    for 3,000 ticks and `ROCKET.INI` for 500 (everyone is dead by 504), as
    do the other eight test maps. The campaign maps part where they did
    before (SCJ03EA still matches for 300 ticks), and a debug build runs
    all 71 for 3,000 ticks without hitting a "not ported" assert.
  - Not understood yet: with grenadiers and flamethrowers in one fight, the
    computer's hunters part from the real game at tick 38. After the
    player's men die, our hunters break a tie between the bodies with
    `rand()`; the real game makes no call. Nothing in `Greatest_Threat`,
    `Evaluate_Object` or `Assign_Target` explains it. Skipping dead
    objects makes that map match for 3,000 ticks, but a probe with two live
    riflemen far off shows that isn't the real rule.
  - Not checked against the real game yet: the chem warrior, a tree burning
    down, walls being knocked down.
  - Not ported yet: the blossom tree, vehicles scattering from a grenade.
  - Next: vehicles and buildings choosing targets and firing.
- **Phase 4, third slice (2026-12-09): vehicles fighting:**
  - Data: units gain their explosion, crew, transporter, firing-animation and
    immunity flags.
  - Turrets (`TurretClass`, `TarComClass`): where the barrel is and how far it
    reaches (`Fire_Data`, `Fire_Coord`; range counts from the barrel's end),
    which way shots leave (`Fire_Direction`), `Can_Fire` (turning, facing,
    moving with a locked turret), and the turn: reload, aim the turret (or a
    turretless tracked vehicle's body), fire.
  - Vehicles find targets (`FootClass::Greatest_Threat`), attack and hunt; a
    computer's crusher runs down a soldier close by (`Approach_Target`, and
    when one shoots it) and crushes enemy soldiers it drives over
    (`Overrun_Square`), warning them first from the ninth mission on.
  - `UnitClass::Take_Damage`: smoke once below half strength, the explosion,
    and a crewman half the time (soldiers can now be made during play:
    `InfantryClass::Unlimbo`); the vehicle is removed. The hovercraft is
    immune.
  - Vehicles scatter (`UnitClass::Scatter`, `Nearby_Location`); the gunboat
    sails off the map's edge and back, hunting as it goes; the mammoth tank
    and visceroid mend; a vehicle left on guard outside the map goes away.
  - Found: the real game crashes when one object's turn removes two objects
    and it is first in the logic list (see the test maps' README).
  - Result: `TANKS.INI`, `CREW.INI`, `CRUSH.INI` and `JEEP.INI` match the
    real game for 3,000 ticks, as do the other eleven test maps (`ROCKET.INI`
    for 500). The campaign maps part at the same tick or later (SCG04WA now
    at tick 64, was 2), and a debug build runs all 71 for 3,000 ticks without
    a "not ported" assert.
  - Not ported yet: the MCV's hunt (deploying), the rocket launcher
    reloading, the dinosaurs' bite, transports' passengers, the harvester
    running home when hurt, cloaking.
  - Next: buildings firing (turrets turning, the obelisk's charge, power),
    and buildings being destroyed.
- **Phase 4, fourth slice (2026-12-09): buildings fighting:**
  - Data: buildings gain their power output and use, crew, repairable and
    immunity flags; houses their starting money.
  - Power: each house's output (following its plants' strength) and use;
    `Power_Fraction`. The houses get a turn (`HouseClass::AI`), so far only
    for the minute-by-minute damage to buildings when short of power.
  - Buildings find targets in range (`Greatest_Threat`, `Assign_Target`),
    turn a turret to face them, and fire (`Fire_Data`, `Fire_Coord`,
    `Fire_Direction`, `Can_Fire`, `Fire_At`, `Mission_Guard`,
    `Mission_Attack`): the guard tower, turret, advanced guard tower (only
    with enough power) and obelisk (charging first, with enough power; its
    laser scorches the ground).
  - `BuildingClass::Take_Damage`: fires once badly hurt, the computer's
    buildings turning on whoever hurts them, and destruction (craters, fires,
    fireballs; eight frames later the building comes off the map, taking its
    concrete, and leaves smoke, scorch marks, craters and sometimes
    survivors).
  - Found along the way: a building is revealed to the player when an
    animation attaches to it and it overlaps a cell they can see
    (`Overlap_Down`), now ported for buildings; and an explosion's animation
    sorts above the projectile's target only if the blast didn't destroy it.
  - The player's scatter order works.
  - Result: `TOWER.INI`, `TURRET.INI`, `RUBBLE.INI`, `OBELISK.INI`,
    `LOWPOWER.INI` and `SCATTER.INI` match the real game for 3,000 ticks, as
    do the other test maps. The campaign maps part at the same tick or later
    (SCG01EA now at tick 3, was 2). A debug build now stops on six of the
    71 campaign maps within 3,000 ticks, at "not ported" asserts for things
    buildings fighting now reaches: SAM sites being hit (SCB35EA, SCG12EA,
    SCG12EB), the computer repairing (SCB37EA, SCG15EC) and calling
    defenders to its base (SCG40EA).
  - Not ported yet: the SAM site (which needs aircraft in flight),
    repairing, selling, factories, the computer's base defence and building,
    and the overlaps of everything but buildings.
  - Next: aircraft flying (Phase 4's last part), or the computer's bases.
- **Phase 4, fifth slice (2026-12-09): harvesting:**
  - Data: buildings gain their Tiberium capacity (refinery 1000, silo 1500).
  - Radio: objects talk in pairs (`Transmit_Message`, and `Receive_Message`
    for objects, technos, foot soldiers and vehicles, vehicles and buildings):
    hello and over-and-out, tethering, and the refinery talking a harvester
    in.
  - The harvester's mission (`Mission_Harvest`): it looks for Tiberium in
    widening rings (each ring's sides shuffled with `rand()`; the player's
    only goes for Tiberium it can see), harvests it a scoop at a time, and
    once full finds the nearest refinery the computer knows of (`BScan`, now
    kept), or one the player has seen.
  - Docking (`Mission_Enter`, `Per_Cell_Process`): the refinery guides the
    harvester onto its pad (another harvester waits nearby with
    `Nearby_Location`), turns it and backs it in, and takes it off the map
    (`Limbo`). The refinery's `Mission_Harvest` unloads it bail by bail
    (25 credits each for the player, 708 for the computer, from a slip in
    the original's arithmetic) into the house's store, capped at its
    capacity, then lets it out (`Exit_Object`, `Unlimbo`) to harvest again.
    Losing a refinery spills what no longer fits, and destroys a harvester
    inside it.
  - Tiberium grows and spreads (`MapClass::Logic`): 30 cells looked at a
    tick, the last of them again the next, so a pass of the map takes 142
    ticks; after each, two cells grow denser and two seed a neighbour (the
    fast-growth option is on, as nothing turns it off in a campaign).
  - Found along the way: the original's `XY_Cell` ORs a cell's row and
    column, so a negative column swallows the row and `Nearby_Location`
    searches the wrong cells to the left; `xy_cell` copies it. Marking an
    object in limbo up or down does nothing. A vehicle's idle mission now
    follows `UnitClass::Enter_Idle_Mode` line by line (an unarmed vehicle
    forgets its target and destination; one arriving ends its radio
    contact).
  - Result: `HARVEST.INI` and `REFINERY.INI` match the real game for 3,000
    ticks, as do the other test maps (`ROCKET.INI` for 500). Eight campaign
    maps now match for 300 ticks (one did before), and the rest part later
    than before, now mostly at teams, triggers and production. A debug build
    stops on the same six campaign maps as before, and no others.
  - Not ported yet: the harvester running home when hurt, the player
    ordering a harvester (to harvest, or to dock), the computer's free
    harvester, silos filling up on screen, and spending credits.
  - Next: aircraft flying (Phase 4's last part), or the computer's bases.
- **Phase 4, sixth slice (2026-12-09): aircraft:**
  - Data: aircraft types gain their top speed and turn rate.
  - Helicopters fly (`FlyClass`, `AircraftClass::AI`): take off, climb to
    flight level, turn and fly to a cell, land (`New_LZ` looks for a clear
    spot near the one asked for), and come home to a helipad, talking to it
    by radio for a free pad. The player's orders move them (only to cells
    the player can see), and new orders end radio contact.
  - Helicopters attack (`Mission_Attack`): pick a spot within range that
    the player can see (`Good_Fire_Location`), fly there, turn and fire in
    pairs, and when out of ammunition fly home to the pad to rearm (half a
    ground unit's delay), then come back.
  - SAM sites (`Mission_Attack`'s states): rise out of the ground, turn,
    fire two missiles, lock, and sink again; underground they take half
    damage plus one. A hit on an aircraft in the air damages only it, and
    only within half a cell; aircraft in the air take half damage, and one
    shot down leaves a fireball.
  - Fixed-wing planes (A10): hunt (`Mission_Hunt`), turn onto the target,
    drop napalm in three runs (reloading between them), then retreat off the
    map edge and are deleted.
  - Found along the way: an aircraft placed in the air stays listed in its
    first cell while it flies, and when it dies the original leaves a dangling
    pointer there (the object freed, flagged in limbo). `Heap::retire` copies
    this: the slot is free to reuse but still readable, and the target scan
    skips objects in limbo, as the original does first thing.
  - Found along the way: a target's worth is its reward plus its risk, and
    `TechnoTypeClass`'s constructor works the risk out from the main weapon
    (damage times reach over rate of fire), ignoring the type table's risk
    figure. The data kept the ignored figure, so tanks and soldiers on hunt,
    and the A10s, picked targets differently from the real game. Found by
    hooking the DLL's `Evaluate_Object` in the oracle and logging its values.
  - Result: `FLY.INI`, `AIRMOVE.INI`, `AIRATTACK.INI`, `SAMSITE.INI`,
    `PLANE.INI`, `HUNT.INI` and `HUNT2.INI` match the real game for 3,000
    ticks, as do the other test maps (`ROCKET.INI` for 500). Eight campaign
    maps now match for 300 ticks (seven before), and none parts earlier. A
    debug build now stops on three campaign maps (it was six; the SAM sites
    are ported), on the computer repairing its buildings and calling
    defenders home.
  - Not ported yet: the C17 and airstrip deliveries, helicopters running
    home when hurt, loaned aircraft, carrying passengers, and the player
    ordering aircraft to attack.
  - Next: the computer's bases (production, the sidebar), or Phase 5's
    triggers and teams.
- **Phase 5, first slice (2026-12-09): triggers:**
  - Scenarios now load their team types (`[TeamTypes]`, kept for the teams
    to come), triggers, waypoints and cell triggers, in the original's
    order, and each object's trigger. The Remaster's fixes to Nod missions
    7A, 9A, 10B, 13B and 13C are made after loading.
  - Triggers spring as in the original's three `Spring`s: from an object
    (attacked, destroyed, discovered by the player), from a cell (a unit of
    the trigger's house moving in), and from each house's turn (time in
    90-tick steps, credits, losses, house discovered, buildings, units or
    everything destroyed after the first 30 seconds, no factories, built
    it), and the player's "attacked" triggers when one of their buildings is
    hit (at most every 70 seconds).
  - Actions ported: win, lose, the drop-zone flare, all to hunt, autocreate
    (the alert), production, destroying the `XXXX`/`YYYY`/`ZZZZ` triggers,
    allow win, and win on capture / lose on destruction. A won or lost game
    stops before the frame counts, as the oracle's driver sees.
  - Found along the way, and kept: the original deletes a trigger destroyed
    by `Dstry Trig 'XXXX'` twice, so an "allow win" trigger lowers its
    house's count of blockers by two; a trigger removed during a house's
    turn has the next one in the list skipped that turn; 13B's added cell
    trigger never springs, as its cells aren't marked; and test maps must
    have CRLF line endings, or the DLL reads nothing.
  - Fixed along the way: an object put into the ground layer was placed by
    the others' sort coordinates as of the last sort, not where they stand
    now, so a moving tank's muzzle flash could land on the wrong side of it.
  - Result: `TRIGTIME.INI`, `TRIGKILL.INI`, `TRIGCELL.INI`, `TRIGWIN.INI`
    and `TRIGLOSE.INI` match the real game for 3,000 ticks, ending on the
    same tick where they end; the other test maps still match (`ROCKET.INI`
    for 500). Campaign maps match as before (eight for 300 ticks); SCB10EB
    now parts at tick 4 rather than 2.
  - A debug build now stops on 62 of 71 campaign maps, nearly all on what
    comes next: making teams and reinforcements (42) and the computer's
    production (17).
  - Not ported yet: teams (making them, their missions, the house's
    autocreate teams), reinforcements, the special weapons and air strike,
    the computer's production, and civilian evacuation.
  - Next: teams, then reinforcements.
- **Phase 5, second slice (2026-12-09): teams:**
  - Teams under way: recruiting the house's soldiers and vehicles of the
    kinds wanted (by priority), gathering, setting out at full strength (or
    forced), and the missions in turn: attacking bases, units, civilians or
    anything, moving to cells and waypoints, guarding, retreating, defending
    and looping, each timed one ending on time. A member hurt by an enemy
    turns its team on the attacker; a beaten reinforcable team falls back
    towards the house's least threatened unarmed building.
  - The houses make teams: every 90 ticks the best team type they may have
    more of, and on alert a few autocreate ones; the Create Team and Dstry
    Teams trigger actions too. Members leave teams on dying, going into
    limbo, and all-to-hunt; a team member is never deleted for guarding off
    the map, and never runs down whoever shot it.
  - The houses' threat maps (4x4-cell regions rated by enemy risk as objects
    go down onto the map and come up off it), and members of round-about
    teams (541 of the campaign's 666 team types) finding paths round the
    regions rated above their team's risk.
  - Found along the way: with team types but no `[Triggers]` section, the
    real game crashes as the scenario starts.
  - Result: `TEAMMOVE.INI` and `TEAMATK.INI` match the real game for 3,000
    ticks; the other test maps still match. Campaign maps matching for 300
    ticks: twelve, up from eight (SCB06EA, SCB06EC, SCB07EC and SCG04WB);
    SCB10EB, SCB37EA, SCG01EA and SCG02EA match for longer.
  - A debug build now stops on 52 of 71 campaign maps: the computer's
    production (25), reinforcements (23), its repairs (2) and calling
    defenders (2). None stops on teams.
  - Not ported yet: aircraft in teams, transports unloading for a team, and
    team missions aimed at objects (none comes up in the campaign yet).
  - Next: reinforcements.
- **Phase 5, third slice (2026-12-09): reinforcements by land and air:**
  - The Reinforce. trigger action (`Do_Reinforcements`): the members made
    for the house, forced into a team when the type has missions, and
    brought in from the house's edge (`Calculated_Cell`), or by air to the
    reinforcement waypoint (27). Transports carry the rest in; aircraft
    carrying others, and the A10, are lent and leave when done.
  - Transports: the APC's unload (turn, open the door, one out at a time,
    close it), a destroyed vehicle's passengers getting out and scattering,
    the transport helicopter landing to let its soldiers out (each held by
    radio until clear of it), and transports unloading for a team.
  - Helicopters in teams: waiting in the air for the team, heading for a
    clear landing zone near the team's target, and flying home off the map
    once lent and empty.
  - Found along the way: the original's `IsRotating` is never set for a
    vehicle, so a turning APC opens its door.
  - Result: `REINF.INI`, `APC.INI`, `A10.INI`, `TRAN.INI` and
    `TRANTEAM.INI` match the real game for 3,000 ticks; the other test maps
    still match. Campaign maps matching for 300 ticks: fifteen, up from
    twelve (SCB04EA, SCB10EB and SCG12EA); SCB01EA and SCG12EB match for
    longer.
  - A debug build now stops on 40 of 71 campaign maps: the computer's
    production (29), reinforcements by sea (7), its repairs (2) and calling
    defenders (2).
  - Not ported yet: the hovercraft and gunboat, the cargo plane, and
    vehicles boarding transports.
  - Next: reinforcements by sea.
- **Phase 5, fourth slice (2026-12-09): reinforcements by sea:**
  - By beach: the hovercraft comes in from the bottom edge to the beach
    (`Calculated_Cell`'s first land cell above the water), puts all its
    passengers down at once in front of it, and goes back off the map,
    lent; one in a team unloads for the team instead.
  - By shipping lane: the gunboat comes in off the east edge on the first
    row of water right across the map, lent, heading for the west edge.
    Its wake animation is set going too, which only shows in drawing.
  - Passengers are listed after the hovercraft while it carries them, as
    the real game draws them. Soldiers still held by their transport keep
    their destination when blocked, so they wait instead of falling back to
    guard.
  - Result: `HOVER.INI` and `SHIP.INI` (each with a script-written BIN for
    its water) match the real game for 3,000 ticks; the other test maps
    still match. Campaign maps matching for 300 ticks: seventeen, up from
    fifteen (SCG01EA and SCG06EA, both to 1,500); SCG07EA, SCG11EA and
    SCJ01EA match for longer.
  - A debug build now stops on 35 of 71 campaign maps: the computer's
    production (31), its repairs (2) and calling defenders (2).
  - Not ported yet: the cargo plane, and vehicles boarding transports.
    SCG09EA's gunboat reinforcement isn't reached in 3,000 ticks, so only
    the test map checks it in a team.
- **Phase 5, fifth slice (2026-12-09): the computer's production:**
  - Factories (`FactoryClass`): the item is made at once, in limbo, and
    paid for in 108 steps at a rate set by its build time
    (`Time_To_Build`: cost, the computer's buildings slower on normal
    difficulty, Nod's vehicles a quarter quicker, longer short of power),
    each step held back until the money is there. A factory outlives its
    building, as in the original.
  - What to build (`Suggest_New_Object`): soldiers and vehicles the house's
    teams and prebuilt team types want, less the teamless ones standing
    about, picked at random among the most wanted it can build and afford;
    a harvester first for the computer with a refinery and none. Counts
    against `MaxUnit`/`MaxBuilding` as the original keeps them.
  - Letting it out (`Exit_Object`): soldiers walk from the barracks or hand
    of Nod to the first free exit cell; vehicles start inside the weapons
    factory, which opens its door, clears the way, drives them out on their
    track and closes it (`Mission_Unload`, the door). A vehicle being let
    out is listed after the factory, which draws it.
  - The construction yard rebuilds the base: `[Base]` and
    `Next_Buildable`; friendly units on the site are asked to move off
    first (`Flush_For_Placement`); the building is set down mid-game
    (`Unlimbo` now places scenario and built buildings alike), plays its
    going-up animation (its length from each `MAKE.SHP`, drawn from that
    shape), then opens (`Mission_Construction`, `Grand_Opening`, with the
    refinery's free harvester) facing its `StartFace`.
  - Found along the way: a building's `Enter_Idle_Mode` (idle animation and
    guard), which the weapons factory needs after each vehicle. Data:
    costs, tech levels, owners, buildability, exits and start facings,
    checked against the source by the generators.
  - Result: `HAND.INI`, `PYLE.INI`, `WEAP.INI` and `BASE.INI` match the
    real game for 3,000 ticks, as do the other test maps. Campaign maps
    matching for 300 ticks: 27, up from 17 (SCB02EA, SCB05EA, SCB07EB,
    SCB10EA, SCG03EA, SCG04EA, SCG05EB, SCG05WB, SCG07EA, SCG12EB);
    SCB02EB and SCB03EA match for longer.
  - A debug build now stops on 6 of 71 campaign maps, down from 35: the
    computer's repairs (2), calling defenders (2), the cargo plane (1) and
    a team mission aimed at an object (1).
  - Not ported yet: the airstrip's deliveries (the cargo plane), the base
    defending a building site from an enemy, a building going up in radio
    contact with its builder, and the player's production (the sidebar).
- **Phase 5, sixth slice (2026-12-09): the cargo plane:**
  - The airstrip's vehicle is flown in (`Create_Special_Reinforcement`): a
    one-off transient team type ("TEMP", freed with its last team) sends a
    cargo plane in from the east edge, level with the runway, carrying it.
  - The plane's unload (`AircraftClass::Mission_Unload`, fixed wing): it
    calls up its airstrip (or the nearest that will take it; circling, or
    leaving if the house has none), flies at it at full speed, coming down
    over the last six cells, drops the vehicle at the airstrip's first free
    exit cell, and flies back off the map. A plane leaving with its cargo
    still aboard refunds it.
  - Team missions aimed at objects now decode their targets (`TARGET`
    values); a negative waypoint (SCG07EA's `Move:-16`) reads as cell 0,
    as it does in the real game.
  - Found along the way: soldiers ending a step on Tiberium take 2 points
    of fire damage (not the chemical warrior); silos show how full the
    house's storage is.
  - Result: `AFLD.INI` and `TIBWALK.INI` match the real game for 3,000
    ticks, as do the other test maps. Campaign maps matching for 300 ticks:
    30, up from 27 (SCB02EB, SCG02EA, SCG04WA); SCG07EA matches for 3,000.
  - A debug build now stops on 5 of 71 campaign maps: the computer's
    repairs (2), calling defenders (2), and cloaking (SCG36EA, now past
    its airstrip).
- **Phase 5, seventh slice (2026-12-09): the computer repairs and defends
  its base:**
  - Repairs (`BuildingClass::Repair`, the repair step in
    `BuildingClass::AI`): a computer building at a quarter strength or less
    (half after mission 6, three quarters after 10) is repaired while the
    house has 1,000 credits: 5 points every 15 frames, each step costing
    its share of the price, halved and scaled to 40%, until whole or out of
    money.
  - Defenders (`TechnoClass::Base_Is_Attacked`, `FootClass::Rescue_Mission`,
    `TeamClass::Suspend_Teams`): an unarmed computer building or harvester
    hit by an enemy soldier or vehicle breaks up its low-priority teams for
    two minutes and sends the soldiers and vehicles best placed to help,
    strongest first, until they outweigh twice the enemy's risk; an enemy
    on a building site does the same. They hunt it (`MISSION_RESCUE`).
    The original's pick of a seventh candidate reads past the end of its
    list; not ported, and no campaign map gets there.
  - A computer harvester hit while laden and below half strength heads for
    a refinery; one hit by a soldier runs it down from build level 9.
  - Found along the way: a custom map's build level is `[Basic]
    BuildLevel`, or 98, not its scenario number (every test map is one);
    a vehicle sent to move stops harvesting and closes its door
    (`UnitClass::Mission_Move`).
  - Result: `REPAIR.INI` and `DEFEND.INI` match the real game for 3,000
    ticks, as do the other 50 test maps. Campaign maps matching for 300
    ticks: 31, up from 30 (SCB37EA, which also matches for 3,000).
  - A debug build now stops on 2 of 71 campaign maps: cloaking (SCG36EA)
    and technicians leaving buildings (SCG40EA).
- **Phase 5, eighth slice (2026-12-09): the blossom tree:**
  - Most campaign maps parted from the real game at tick 2, its first
    logic pass, with a few `rand()` calls missing. The oracle's trace gave
    their return address; disassembling the DLL there showed an
    `IRandom(1, 5000)` in an object's AI with an animation stage, rate and
    flags: `TerrainClass::AI`, the blossom tree.
  - Ported: each turn a blossom tree has a 1 in 5,000 chance to grow its
    pod; grown, a 1 in 256 chance a turn to start puffing spores, which
    hurt what is around it, and after each puff an even chance to stop.
    The spores' odds come from the Westwood library's own `Random()`, a
    shift register over `RandNumb`, which the single-player game never
    seeds (it starts at `0x12349876`).
  - Result: `BLOSSOM.INI` matches the real game for 3,000 ticks, as do the
    other 52 test maps. Campaign maps matching for 300 ticks: 59, up from
    31; SCG22EA, SCB30EA and SCG40EA match for 3,000. Of the 11 left, 6
    part on stealth tanks (cloaking), 2 on engineers, 1 on a dinosaur, and
    SCB01EA and SCB03EA as before.
- **Phase 5, ninth slice (2026-12-09): cloaking:**
  - Ported the stealth tank's cloaking device (`TechnoClass` cloaking, new
    `cloak.rs`): a stealth tank that hasn't fired for a second fades out
    over 38 ticks, badly damaged ones only now and then and sometimes
    giving up halfway. Starting to cloak and vanishing both take it out of
    its team and make everyone after it let go of it (`Detach_All(false)`,
    which leaves bullets in flight and its owner's selection alone); once
    hidden, the computer's drives off somewhere. Enemies can't target it or
    see it in their way. It fades back in to fire and after crushing
    someone, and shimmers (half visible again) when hit, when a vehicle
    bumps into it, and when it arrives next to an enemy scanner: any
    soldier, or a guard tower, advanced guard tower, obelisk, gun turret,
    HQ or prison (`is_scanner`, now in the building table).
  - The oracle's listing draws hidden vehicles too (the Remastered
    renderer's virtual window shows them shadowy), so their shapes are
    listed as normal; the still renderer hides an enemy's.
  - Result: `STEALTH.INI` matches for 3,000 ticks (cloaking, giving up,
    uncloaking to fire, and every kind of shimmer), as do the other 53 test
    maps. Campaign maps matching for 300 ticks: 64, up from 59. Of the 6
    left: SCG15EB parts at tick 223, where a computer flame tank's
    "discovered" trigger springs a tick early in the real game: a vehicle
    is revealed when its sprite overlaps a visible cell
    (`Overlap_List`/`Coord_Spillage_List`), which is only ported for
    buildings. The others: engineers (SCG36EA, SCG41EA), a dinosaur
    (SCJ01EA), and SCB01EA and SCB03EA as before.
  - A debug build now stops on 1 of 71 campaign maps: technicians from
    buildings (SCG40EA).
- **Phase 5, tenth slice (2026-12-09): revealing by overlap:**
  - A moving object is put down in every cell its picture spills into
    (`Overlap_List`), and one that spills into a cell the player can see
    is revealed, a tick or more before it enters one. Only buildings did
    this. Ported `Coord_Spillage_List` and the vehicle, soldier and
    helicopter overlap lists: a vehicle's grows when selected, firing,
    burning or big (`is_gigundo`, now in the unit table: the mammoth and
    medium tanks, harvester, MCV, rocket launcher, hovercraft, gunboat and
    dinosaurs), a soldier's when doing more than walking or selected. The
    overlap is also marked again (which can reveal) when an object is
    selected or unselected, catches or loses fire or smoke, and on every
    `Detach_All` (the original unselects there either way).
  - Not kept: each cell's overlapper list, only used for drawing; the
    original skips revealing through a cell whose list still holds the
    object from before, which only matters for an object not yet found.
  - Result: all 54 test maps still match for 3,000 ticks. Campaign maps
    matching for 300 ticks: 66 of 70, up from 64; SCB01EA, which had
    parted at tick 227 since the first campaign runs, now matches for
    3,000. SCG15EB now parts at tick 346, on a computer harvester's
    animation (not looked into yet). Left: engineers (SCG36EA, SCG41EA),
    a dinosaur (SCJ01EA) and SCB03EA (tick 116, a jeep). The debug sweep
    still stops only on SCG40EA (technicians).
- **The playable game, first slice (2026-12-09): the game runs live:**
  - `td-game SCENARIO` now plays: the simulation ticks at 15 Hz in Bevy's
    fixed update and the map picture is redrawn after each tick. P pauses.
    Left click selects one of your objects (shift adds), a left drag
    selects your units and soldiers inside the box (`Select_These`), a
    left click on the ground moves the selection, and a click on the only
    selected unit deploys it. `--commands` plays a command log as well as
    the mouse, for screenshots.
  - The original's game speed setting: `--speed 0-7` and the `+`/`-`
    keys. The game waits that many sixtieths of a second between ticks
    (`FrameTimer.Set(Options.GameSpeed)`); the default, 4, is 15 a
    second, and 0 means as fast as it can, at most 60. Speed only changes
    how often ticks happen, so it doesn't touch the simulation.
  - Next for the game: attacking by clicking an enemy (`What_Action` on
    an object), with the original's animated cursors from `MOUSE.SHP`
    (the green-and-white move reticle, the attack ring with its moving
    red triangles, and the rest of the `MouseControl` table); then the
    shroud, and drawing aircraft and projectiles.
  - Selected objects get the original's white corner brackets and health
    bar, sized by each type's `Dimensions` (`TechnoClass::Draw_It`). Not
    yet: the bar's darkened backing and pips.
  - The MCV unfolds (`Try_To_Deploy`, the MCV's `Mission_Unload`, and the
    `ACTION_SELF` click): it turns to face south-west, then gives way to a
    construction yard north-west of it with the same share of strength.
    With no room it stays an MCV; the "can't deploy" voice waits for
    audio. A new `deploy` command (the oracle driver clicks the selected
    object's centre) and the DEPLOY test map check it.
  - The game data is found without being told: `--data`, then
    `RUSTYDAWN_TD_DATA`, then the usual Steam libraries (Linux native,
    snap and Flatpak; macOS; Windows) and any extra library listed in
    `libraryfolders.vdf` (`td_assets::locate_data`, used by both
    binaries). This was Phase 0's data-dir item.
  - Result: all 55 test maps that run still match for 3,000 ticks (ROCKET's
    oracle run still fails), DEPLOY among them. Campaign maps matching for
    300 ticks: still 66 of 70. Run for 1,000 ticks, four more part later:
    SCG04EA (345), SCG15EB (346), SCB11EA (756) and SCG12EA (905).
- **The playable game: attack orders and the cursors (2026-12-09):**
  - A left click is now the original's: the object under the pointer
    (`Close_Object`: the nearest in the 3×3 cells round it, only in a cell
    the player can see, a building measured from each of its cells, an
    aircraft from where it is drawn), then each kind of selected object
    says what it would do (`What_Action`, with the unit, soldier, aircraft
    and building versions), the one with the most urgent action is chosen
    (`Best_Object_Action`: attack before move), and every selected object
    acts on its own answer (`Active_Click_With`). So clicking an enemy
    attacks it, an unarmed vehicle drives at soldiers to crush them, a
    building in range attacks, and clicking a friendly object selects it.
    The attack voice reply's `Sim_Random` draw is kept. Not yet: entering
    transports and buildings, capturing, sabotage, the keyboard modifiers.
  - The `deploy` command became `click KIND ID`: the oracle driver finds the
    object in the DLL's layers and clicks where it is drawn. The ATTACK
    test map checks the cases above.
  - The cursors: `MOUSE.SHP` is an older shape-block format
    (`td_formats::shape_block`; the Remaster's decoder is assembly missing
    from its source, so Vanilla Conquer's C version is the guide), and
    `td-headless shp png` renders it. The game draws the original's
    animated cursors in place of the system's (`MouseControl`'s frames,
    rates and hotspots), picked by what a click there would do
    (`World::hover`, from `Mouse_Left_Up`): the move reticle, the crossed
    out one, the attack ring with its moving red triangles, the selection
    brackets and the deploy arrows. Not yet: the screen-edge scroll arrows.
  - Rendering decision: classic art first; the coming drawing work (the
    shroud, aircraft, projectiles) moves to a sprite per object, keeping
    the art set swappable (see layer 2 above).
  - Left: a vehicle whose move ends beside an enemy fires one tick after
    the original (found while building ATTACK, with a plain move; not
    caused by clicking).
- **The playable game: the shroud, aircraft and projectiles (2026-12-10):**
  - The game shows the player's shroud: cells it hasn't seen are left out
    and then filled black over everything, and the edge of what it has seen
    gets one of `SHADOW.SHP`'s twelve soft edges, picked by which cells
    beside it (or failing those, at its corners) are mapped, and drawn
    through the original's four-shade table (`Cell_Shadow`, `Redraw_Shadow`,
    `Redraw_Shadow_Rects`). `td-headless map png` still shows everything.
  - The air and top layers are drawn after the ground: aircraft (body by
    their body facing, the Orca leaning at speed, the transport's door, a
    hovering helicopter's bob, the rotors spinning on the ground or a dark
    blur in the air, the transport's two rotors placed fore and aft by
    `Move_Point`) and projectiles (pointing their way, napalm and grenades
    animated, translucent missiles). Anything in the air casts a shadow:
    the original draws it with `SHAPE_FADING|SHAPE_PREDATOR`, which
    `CC_Draw_Shape` turns into a ghost through `SpecialGhost`, darkening
    the ground 100/256 toward black under every pixel of the shape.
  - The hover bob counts game frames, where the original counts the times
    the aircraft was drawn (`Jitter`); the classic order is used (shadow,
    then body), not the Remaster's (`WINDOW_VIRTUAL`).
  - `td-headless run ... --png FILE [--scale N] [--unshroud]` saves the
    player's view after the last tick, through the same renderer as the
    game, for checking drawing without a window.
- **The playable game: the end of a mission (2026-12-10):**
  - Winning or losing shows the original's banner, "Mission accomplished"
    or "Mission failed" in `VCR.FNT`, centred on the battlefield for three
    seconds with the mouse hidden (`Do_Win`, `Do_Lose`,
    `Fancy_Text_Print` with `TPF_VCR`). The text comes from the game's
    own string table, `CONQUER.ENG` (numbered as in `CONQUER.H`).
  - After a loss, the original's message box asks "Would you like to replay
    this mission?" (`CCMessageBox::Process`): `BTEXTURE.SHP` filling, the
    `OPTIONS.SHP` corner pieces, green text in `GRAD6FNT.FNT` through the
    gradient palette, and raised Yes/No buttons, laid out for the 640×400
    screen. Left and right pick a button and Enter chooses it, or a click.
    Yes starts the mission again from the world as loaded; No quits.
  - New: `td_formats::Font` (the `.FNT` bitmap fonts) and `StringTable`,
    `td_data::text` (string numbers) and `td_assets::ui` (dialog boxes,
    buttons and text on a palette canvas, for the sidebar and menus
    later). `td-game` also takes a path to a scenario `.INI`.
  - Not yet: the announcer, the movies, and after a win the score screen
    and the next mission (all since come, see below).
  - `tools/oracle/playthrough.py` writes a command log that plays a
    mission with ordinary clicks (it waits for reinforcements, then sends
    everything armed at the nearest enemy). Its SCG01EA log wins in
    rustydawn at tick 2,802; `compare.py --play SCG01EA` plays it in both
    engines. The real game parts at tick 1,724: a jeep, stopped behind
    the other jeep on the same move order, gives up its move there and
    fires at a nearby soldier, while ours waits and drives on. Two jeeps
    alone reproduce it (the other soldiers don't matter); the cause isn't
    found yet. `Start_Of_Move`, `Can_Enter_Cell`, `Basic_Path`,
    `Per_Cell_Process` and the click path were checked against ours.
- **SCG01EA played through, matching the original (2026-12-10):**
  - The bot's SCG01EA command log now plays identically in both engines
    to the end: every tick matches, and both win at tick 2,794. This is
    the Phase 5 milestone's scripted play-through.
  - The oracle driver can dump an object's memory as the game holds it
    (`--dump KIND ID BYTES`), which showed what the export doesn't: each
    unit's mission, target, destination, path and `PathDelay` (offsets in
    tools/oracle/README.md).
  - The two differences it found, both parts of `DriveClass::Start_Of_Move`
    left out before:
    - A vehicle whose next cell holds (or is reserved by) an enemy puts its
      move aside and attacks it (`Override_Mission(MISSION_ATTACK, ...)`),
      both for the next cell and the second cell of a corner track.
      `BLOCKED.INI` shows it. Soldiers already did this; the code is now
      shared (`attack_in_the_way`).
    - A vehicle with a friend standing in its way asks it to move:
      `Incoming(0, true)` with scattering forced on, so even the player's
      units shift to a nearby free cell. This is done for the blocked next
      cell, the second cell of a corner, the first step of a newly found
      path, and, when no path is found, the cell ahead (or the destination,
      if it's next door).
  - Also ported: following a soldier or vehicle, a vehicle's path is cut
    to the distance to it (`Path[dist] = FACING_NONE`).
  - Still not ported in this area: a harvester or computer vehicle asking a
    friend to move when jumping between tracks mid-move (`While_Moving`).
- **Sound (2026-12-10):**
  - `td_formats::Aud` decodes the game's `.AUD` files: Westwood's delta
    compression (effects) and the SOS 4:1 ADPCM (speech). Every sound the
    tables name decodes; a few aren't in the classic archives, and play
    nothing, as in the original. `td-headless aud NAME --wav FILE` saves one.
  - The tables come from AUDIO.CPP (`tools/gen_sounds.py`:
    `SoundEffectName[]`, `Speech[]`); the animations' sounds from ADATA.CPP.
  - The sim records what is heard (`td_sim::sound`), where the original
    calls `Sound_Effect` and `Speak`: weapons, animations (explosions),
    screams, the crush, Rambo's and Moebius' remarks, buildings blowing up
    and going up, the Obelisk charging, cloaking, replies to the player,
    the announcer (reinforcements, unit lost, base under attack, can't
    deploy, silos needed, low power, insufficient funds), and the end of a
    mission. None of it changes the game: the random numbers it uses are
    the ones the original draws anyway.
  - The oracle driver prints the DLL's sound events (`--sounds`), and
    `compare.py --sounds` checks them tick by tick: the SCG01EA play-through,
    every test map and the campaign missions through tick 1,000 (up to where
    their game state parts) match, sound for sound. ("New construction
    options", which comes from the sidebar's `StripClass::Add`, matches
    since the player's production.)
  - Two classic rules the DLL leaves to its client are kept: a selection
    the DLL leaves silent still answers, if nothing else answered that tick
    (its words from a random number of its own), and the end of a mission
    cuts the announcer short to say so (`Do_Win`, `Do_Lose`).
  - `td_assets::audio` plays them by the original's rules: full volume on
    screen; off it, fainter with distance from the screen's corner (25 to
    127 of 255) and only to one side when far off to that side; five
    channels taken by priority; one announcement waiting at a time. The
    original's `In_View` compares signed distances, so a sound above or left
    of the screen counts as on it; that is kept. Volumes are linear, as the
    DOS driver's were, at CONQUER.INI's default (0xA0).
  - td-game plays them through Bevy's audio (one endless source reading the
    mixer); `M` mutes. `td-headless run --sound FILE.wav` renders a run's
    sound to a WAV file, with the whole map on screen.
  - Not yet: music (the score; since come, see below), the sidebar's and other interface sounds,
    the nuke and ion cannon, and a volume control.
- **The player's production (2026-12-10):**
  - The sidebar's lists (`td_sim::sidebar`): each of the player's buildings,
    once found, offers what it can make that the player can build
    (`Update_Buildables`, `Can_Build`'s prerequisites and mission levels,
    with a better building standing in for some, and its special cases).
    An entry goes when nothing could build it any more (`Recalc`). The
    house works this out again after a building arrives, opens, is found
    or is destroyed. Every new entry outside loading is announced ("new
    construction options").
  - The buttons, as the DLL's sidebar requests: start (announced, and
    carried out at once), hold and resume, cancel (refunded), pick up a
    finished building and set it down: next to the base (each cell's
    neighbours, the house's own or a building of its own), else "cannot
    deploy here". One factory of each kind; the player's factories pay as
    they go, as many steps a tick as the house has factories of the kind.
    A soldier or vehicle walks out of its barracks or weapons factory when
    done ("unit ready" for soldiers; vehicles fall through to
    "construction complete", as in the Remaster). A building going up has
    its construction yard act busy until it is done.
  - The command log and the oracle driver have the verbs (`build`, `hold`,
    `cancel`, `placing`, `place`). `PRODUCE.INI` checks them against the
    real game, sound for sound. The DLL starts a test map without
    `Fill_In_Data`, so its sidebar fills on the first tick, announced; the
    campaign's fills quietly at load. Every test map, the SCG01EA
    play-through and the campaign missions through tick 1,000 (up to their
    known divergences) still match, sound for sound.
  - Not yet: building aircraft (the helipad lists them), the primary
    factory, the special weapons' entries (the sidebar on screen follows).
- **The sidebar on screen (2026-12-10):**
  - The 1995 game's tab bar and sidebar (`td_assets::sidebar`), drawn from
    the 1995 source because the Remaster no longer draws them: the tabs
    with the credits counting toward the house's money (ticking up and down
    as they count), the radar's empty frame, Repair, Sell and Map, the power
    bar (each 100 a sixth of what is left; it bounces when it changes, and
    changes colour as the base runs short), and the two strips of pictures. A picture being
    built wipes round like a clock, a held one says "On Hold", a finished
    one "Ready", and those that can't start yet are greyed out (through the
    general fading table, as the 1995 game built it). The strips scroll
    with their arrows (or the wheel), a picture at a time, smoothly. The
    sidebar comes out when something is added to it; Tab or the Sidebar tab
    puts it away and back.
  - `td-game` lays out the 640×400 screen scaled to the window's height (by
    4, 3, 2, 1.5 or 1), as wide as the window; the map has the rest, with
    its own camera, so zooming and scrolling are unchanged. Left click on a
    picture builds, resumes or picks up the finished building; right click
    holds, or cancels if held or done (`SelectClass::Action`). With a
    building picked up, its footprint and bib follow the mouse over the
    map, hanging down and right from it (the original's centring never
    worked: `Get_Occupy_Dimensions` tests its list backwards), white where
    it may go and red where not (`TRANS.ICN`). The proximity check counts
    the bib as part of the building, as the original's does;
    left click puts it down, right click puts it back. The interface says
    "unable to comply" for a picture whose kind is already being built,
    where the DLL is silent.
  - `td-headless run --screen FILE` saves the screen at the end of a run.
  - Not yet: the Options menu, the help text under the mouse, aircraft,
    the primary factory, the special weapons. (The radar, Repair and Sell
    follow.)
- **The radar (2026-12-10):**
  - `td_assets::radar`, from RADAR.CPP: with a Communications Center (or
    Advanced) and the power for it, the radar opens (its frame's animation,
    with the "radar on" hum the DLL leaves to the interface) and closes
    again when the power runs short or the building goes, as the house's
    logic decided each tick. It shows the map shrunk into its 128×128
    window: the ground as its own tiles scaled down (`Linear_Scale_To_Linear`
    sampling), buildings as blocks of their house's colour, trees, Tiberium
    and walls as 3×3 icons built as `Get_Radar_Icon` builds them (through
    `FadingBrighten` and `FadingGreen`), soldiers as a dot where they stand,
    vehicles filling their cell, cloaked enemies hidden, the shroud black,
    and the view as four green corners that close in after a click.
  - Left click on the radar moves the view there; with something selected
    it sends it there (only moving and attacking: anything else is "can't
    move there"), with the radar's small cursors. Right click, or the Map
    button (lit only with the radar on), zooms in to 6 pixels a cell, the
    radar then following the view.
  - It starts zoomed in, as the source does from the second mission loaded
    on (`Init_Clear` turns zoom off, then toggles it). The first mission
    loaded would leave the zoom unset, but the Communications Center isn't
    buildable until mission 3, so the original never shows it. Vanilla
    Conquer starts on the whole map instead; that could be an option.
  - Not yet: the multiplayer player-names page.
- **Repair and Sell (2026-12-10):**
  - `td_sim::sell`, from BUILDING.CPP: a damaged building being repaired
    gets 5 points back every 15 frames, paid for as it goes, its wrench
    blinking (`SELECT.SHP`); a click switches it on or off (`Repair`, with
    the click or scold the player hears). A building sold (`Sell_Back`,
    `Mission_Deconstruction`) waits for anything docked to leave, lets its
    crew out (one per 200 credits it cost, one to five, at most one
    engineer; civilians are its technicians), makes the money-pile sound,
    plays its going-up animation backwards and is gone: counted as lost,
    the house paid half its price (all of it for the computer). If it is
    destroyed meanwhile, nobody else runs out. A wall sold pays half its
    price at once and its neighbours reconnect (`Sell_Wall`); walls placed
    as structures now own their cells, as `OverlayClass::Mark`'s `ToOwn`
    has it. Only kinds with going-up art can be sold, never the hospital
    (`is_unsellable`, now generated), nor a refinery with its harvester
    inside.
  - The computer now sells a badly damaged building it can't afford to
    mend, when angry (more often in later missions), except GDI's last
    mission's temple; it used to stop there.
  - The commands are the DLL's: `CNC_Handle_Structure_Request` repairs
    only what can be repaired, but sells any building of the player's
    (the interface checks `Can_Demolish`), and `INPUT_REQUEST_SELL_AT_POSITION`
    sells a wall. The command log has `repair building ID`, `sell building
    ID` and `sell wall CELL`; `SELL.INI` checks them against the real game,
    sound for sound.
  - On screen: the Repair and Sell buttons are toggles, pressed while
    their mode is on (`Repair_Mode_Control`, `Sell_Mode_Control`: not
    while a building is picked up, nor with no buildings; coming on, they
    empty the selection). In a mode the cursor is the wrench or the dollar
    sign, crossed out where a click would do nothing (`Mouse_Left_Up`); a
    left click repairs or sells, a right click on the map ends the mode,
    and selling the last building ends the Sell mode.
  - Not yet: selling a vehicle on the repair bay (since done, 2026-12-12),
    and a construction yard folding back into an MCV (an option the
    campaign leaves off).
- **Walls from the sidebar (2026-12-10):**
  - A wall the player builds never goes onto the map as a building:
    placed, it becomes a wall overlay in its cell, owned by the player (so
    it can be sold), lets its construction yard go and is deleted
    (`BuildingClass::Unlimbo`'s wall branch, `OverlayClass::Mark`). It must
    be beside the base like any building. A debug build used to stop here.
  - `WALLS.INI` builds sandbags and a brick wall, places one too far from
    the base and the rest beside it, and sells one; it matches the real
    game for 700 ticks, sound for sound. (The digest covers objects, not
    the map's cells; the sounds show each wall going down and the sale
    paying, which needs the player's wall in that cell.)
  - The original's sidebar sorts walls after the other buildings only in
    code it never compiles (`#ifdef NEVER`), so the order stays as it is.
- **The next mission and the briefing (2026-12-10):**
  - `td_sim::campaign`: after a win, the scenario files the next mission
    can be, from the original's map table (`CountryArray`: how many
    countries, and each one's direction and variant), named as
    `Set_Scenario_Name` does, with its random picks for a choice left open
    (none of the campaign's own). GDI's 15 and Nod's 13 end the campaign.
    Scenario names now keep their direction letter.
  - Money carries over as in the 1995 game: the player's credits (not
    their stored Tiberium) at the win, times the next mission's
    `CarryOverMoney` percentage (100 if absent) in the original's fixed
    point, up to its `CarryOverCap`. In the campaign, 36 missions give
    nothing, 15 between 20% and 50%. The Remaster starts every mission
    afresh (`CNC_Start_Instance_Variation` passes no money), so the
    oracle can't check this; the 1995 rule is the baseline.
  - The briefing text: the scenario's `[Briefing]` lines, or else its
    section of `MISSION.INI` (where all of the campaign's are), each
    followed by a space, in a 512-byte buffer.
  - td-game: a mission opens with its briefing, the original's message box
    with a caption (`Restate_Mission`, `Draw_Caption`: "Mission Objective"
    underlined) and one OK button, which the original leaves unlit; the
    game holds until OK (`--no-briefing` skips the first). After "Mission
    Accomplished" the next mission loads in place: the map, the theater's
    palette for the cursors and boxes, the sidebar and radar, the window's
    title. A replay after a loss starts with the money carried over again,
    and without the briefing, as `Do_Lose` does.
  - Not yet (the map where the player picks the next country and the
    movies have since come, see below): the endings (the game
    quits after the last mission); GDI's mission 7 skipped, or the
    sabotaged building gone from it, after the airstrip is blown up in 6
    (needs the commando's charge), and the nuke's pieces carried over.
- **The score screen (2026-12-10):**
  - `td_formats::wsa`: Westwood animations (`.WSA`): the header, frame
    offsets (not counting the palette), each frame an LCW-packed XOR
    delta, and the loop delta back to frame 0. The player steps as
    `Animate_Frame` does, forward, backward or round through the loop,
    whichever is shorter. `td-headless wsa NAME --png` saves frames.
  - `td_sim::score`: the figures, as `ScoreClass::Presentation` works them
    out. Minutes are `ElapsedTime / TIMER_MINUTE + 1`, with 4 timer ticks a
    game tick. Leadership is the player's objects in the logic list
    against those plus GDI's losses, whichever side the player is on (as
    the original). Efficiency is money left + 1 against harvested +
    initial + 1. The total is `(leadership*40 + 4600 + efficiency*14)/100`
    times `BuildLevel + 1`. All of it is in the original's fixed point.
    `World::initial_credits` (C++ `InitialCredits`) is the INI's credits
    plus any carried over.
  - `td_assets::score_screen`: GDI's show, ported step for step as
    straight-line code against a `Host` that presents each frame and
    waits a tick (1/60 s, the original's timer). Its parts:
    - The pages: the 320×200 picture, stretched onto the even lines of
      the 640×400 screen with `SCORPAL1.PAL`'s blending table (Vanilla
      Conquer's port of the 1995 `Interpolate_2X_Scale`, mode 0; the
      Remaster compiles it out), and the text page copied over it through
      the blit list (`TextBlitClass`, 128 entries).
    - The objects: the typed-out strings (`ScorePrintClass`), the clock,
      the hall-of-fame banners and the credits counter (`ScoreTimeClass`,
      `ScoreCredsClass`, with their sounds), and the zooming letters
      (`ScoreScaleClass`).
    - The sequence: the count-up, the two bar graphs (`Do_GDI_Graph`), the
      money (`Show_Credits`), and the hall of fame and name entry
      (`Input_Name`, `Animate_Cursor`).
    - The original's quirks are kept: a key skips the count-up only while
      it still has more than 5 steps to go, and the player always reaches
      the hall of fame, because the last place is cleared when its score
      isn't lower. So the "click to continue" branch is never reached.
  - `td-headless score SCENARIO --commands LOG --at TICKS --key TICK:NAME`
    plays to the win and saves frames of the show. SCG01EA's win runs to
    1827 ticks with a name typed. Its sounds are counted: 231 beeps, 52
    clock ticks.
  - td-game: after the win's banner the show runs on its own thread,
    sending frames and sounds, and taking key presses and clicks. It is
    drawn at the interface's scale over black. The hall of fame is kept in
    `HALLFAME.DAT` in the user's data folder (`$XDG_DATA_HOME`, `%APPDATA%`
    or `~/.local/share`, under `rustydawn`). As in `Do_Win`, there's no
    score screen after GDI 15 or Nod 13.
  - Not yet: Nod's screen (`Do_Nod_Casualties_Graph` with its
    infantrymen, `Do_Nod_Buildings_Graph`, the logo's
    `Bit_It_In_Scale`; done later, below), so a Nod win goes straight to
    the map; the win music
    (THEME_WIN1, since come, see below); Ctrl+Q; and the mouse drawn
    into the frame (the game's own cursor shows instead).
- **The map of the world (2026-12-10):**
  - `td_assets::show`: the score screen's machinery, moved out to be
    shared. It covers the pages, the blending table (now switchable), the
    blit list, and the objects (typed strings one or ten letters a tick,
    looping shapes, zooming letters). It adds `Bit_It_In_Scale` (the
    shuffled-pixel dissolve, with its V-shaped "dagger") and
    `Create_Palette_Interpolation_Table` (the 1995 code, used when a
    table's file is missing; the Remaster compiles it out). The score
    screen renders the same frames as before the move, checked pixel for
    pixel.
  - `td_formats::cps`: compressed pictures (`Load_Uncompress`: stored or
    LCW, with an optional palette). `WsaPlayer::show_on` draws onto a page
    at the animation's place, XORing whatever is there, as
    `Animate_Frame` does with WSA_OPEN_TO_PAGE.
  - `td_sim::campaign::map_choices`: how many countries the map offers.
  - `td_assets::map_select`: `Map_Selection` and `Print_Statistics` for
    both sides, step for step. It uses the table's screen columns
    (`Start`, `ContAnim`, `CountryColor`, `CountryShape`), `_countryx/y`,
    `GDIStats` and `NodStats`, and the click map (`CLICK_E.CPS` and
    others). Kept from the original:
    - the borders blinking (palette colours 249 to 254 turning every 4
      ticks);
    - the crosshairs' frames 3 and 4 repeated 4 times;
    - the strip saved before the first advance is put back a row lower
      after the second;
    - the last map's frame-23 case falling through into 35's;
    - the pause after each heading taking the length of the string three
      numbers on (`Text_String(id + 3)`);
    - Egypt's colours 0x80/0x81 read as 0xA0, and Nod's country-index
      hacks;
    - the text left on the odd lines until the next frame is composed.
  - A `Call_Back_Delay(0)` is a frame, so a dissolve takes a tick for every
    two rows (100 ticks); the 1995 machine took about as long to draw them.
  - Missing files:
    - The globe (`HEARTH_E.WSA`/`EARTH_E.WSA`, with its messages, strings
      742 to 748, which the Remaster's `CONQUER.ENG` lacks too) isn't in
      the Remaster's archives. The original's code then skips it, as it
      does here, and it plays if found (not seen).
    - For the last mission, `HBOSNIA.WSA`/`HSAFRICA.WSA` are missing. The
      DOS `BOSNIA.WSA`/`S_AFRICA.WSA` stand in, without the printed
      "ENHANCING IMAGE", which their frames already carry. This is
      Vanilla-Conquer's 320×200 path.
  - `td-headless worldmap SCG03EA --at TICKS --click TICK:X,Y` runs the
    map. Clicks picked the right choice:
    - GDI 1, 3 (after a miss), 4 from the west, and 14 (the last map);
    - Nod 1, 8 (Egypt's hack) and 12 (the last).
    The selection starts about 1210 ticks in (about 1560 on the last
    maps).
  - td-game: the show's thread runs the score screen (GDI) and then the
    map, and returns the choice, which `advance` uses to pick from
    `next_missions`. Left clicks go to it with their place on the 640×400
    screen. The picture's corner is set a quarter pixel past a whole one:
    at 1.5× the nearest texel was otherwise a tie, and the quad's two
    triangles broke it differently, leaving a seam along the diagonal.
    Seen in the game: SCG01EA, the score screen, the map, then SCG02EA's
    briefing. The keys were sent by a temporary patch, since there is no
    way to click headless; a real mouse click hasn't been tried.
  - Not yet: the map's music (THEME_MAP1, since come, see below); Ctrl+Q.
- **Nod's score screen (2026-12-10):**
  - `ScoreArt` loads either side's files: `ScreenNames` (`SCRSCN1.WSA`
    for Nod), `SNODPAL1.PAL`, and the shapes of each side's graphs
    (`BAR3YLW`/`BAR3RED` for GDI; `LOGOS`, `E1`, `C1`, `FACT`, `RMBO` and
    `FBALL1` for Nod).
  - Nod's branches of `Presentation`, step for step:
    - the logo (`LOGOS.SHP` frame 1) bit in over 128×88 at a tick per row;
    - `Show_Credits` straight after the ratings, at Nod's places;
    - the "NEUTRAL:" and two-line "BUILDINGS LOST:" headings.
  - `Do_Nod_Casualties_Graph` with `Draw_InfantryMen`,
    `Draw_InfantryMan`, `New_Infantry_Anim` and `Draw_Bar_Graphs`:
    - fifteen men from `E1`/`C1`, animated by `IDATA`'s `DoControls`;
    - the bars scaled to 52 pixels when any count is over;
    - the man a bar reaches dies, with `DO_GUN_DEATH` for the first and a
      random one of four deaths after;
    - the last pass draws only the bars, so a final death frame stays on
      screen, as in the original.
  - `Do_Nod_Buildings_Graph`: the factory's 98 frames (damaged from 60,
    worse from 66, gone from 68), the fireballs, and the commando
    walking out. His steps come from `INFANTRY_E5`'s table, as the
    source says, which matches the commando's own.
  - Kept: the five remap tables (`RemapCiv`, `ScoreRemapGrey`,
    `ScoreRemapYellow`, `ScoreRemapBldg`, `ScoreRemapFBall`), stored as
    their changes; `SHAPE_FADING` without `SHAPE_SHADOW`, so shadow
    pixels keep their colour; and the "0" printed under each count first.
  - `Shake_The_Screen(6)` at frame 60: the Remaster only adds to the
    house's `ScreenShakeTime` for its own view, so the 1995 branch is
    ported (from Vanilla-Conquer). It gives 12 frames, each moved up or
    down 2 lines (never the same twice running), a tick each.
  - Fixed in GDI's screen: the second `Call_Back_Delay(60)` after the
    count-up (both sides wait twice; Nod shows the credits between).
  - `td-headless score SCB03EA --made-up MINUTES,LEAD,EFF,TOTAL,...` runs
    the screen on made-up figures, as there is no Nod win log yet:
    - checked with no losses and with heavy ones (bars scaled, everyone
      in a row falling);
    - SCB03EA's figures run through to the name entry.
  - td-game loads the score screen for both sides. Nod's hasn't been
    seen in the window, for lack of a Nod win to play.
- **The movies (2026-12-10):**
  - `td_formats::vqa`: VQA version 2 (all of TD's movies), following
    Vanilla-Conquer's VQA player:
    - chunks: `CBF0`/`CBFZ` (whole codebooks), `CBP0`/`CBPZ` (a codebook
      in parts, a group of frames' worth; `CBP0` parts written straight
      into the codebook being filled), `CPL0`/`CPLZ`, `VPT0`/`VPTZ`;
    - 4×2 blocks: a low and a high byte plane, high 15 a solid colour,
      else a codebook entry. Three codebook buffers; each frame draws
      with the codebook that was whole when it began;
    - sound: `SND0` (PCM), `SND1` (Westwood's compression), `SND2` (IMA
      ADPCM, mono or stereo, through the AUD decoder's).
    - All 101 named movies across `CD1`–`CD3/MOVIES.MIX` decode without
      an error (GDI1, 549 frames, in under 0.1 s); `GameData::open`
      also opens `CD2/` and `CD3/MOVIES.MIX`. Frames checked by eye
      (GDI1, LOGO at 320×200, TANKKILL, LANDING); GDI1's sound saved as
      a WAV (`td-headless vqa NAME --at 0,120 --wav out.wav`) and its
      levels checked, not yet listened to closely.
  - `td_assets::movie::MovieScreen`: the picture centred on a 320×200
    page (Anim_Init's `X1`/`Y1` of -1), stretched to 640×400 by
    `Interpolate_2X_Scale` mode 0 (odd lines black); each palette `&0x3F`
    then 15% brighter (WINSTUB.CPP SetPalette). The `.VQP` blending
    tables aren't in the Remaster; the original then uses a zeroed
    table (every other column black), so the table is made with
    `Create_Palette_Interpolation_Table` from each palette instead.
    Palette entry 0 isn't forced to black (LANDING's borders are a dark
    red), as in SetPalette.
  - `td_sim::campaign::Movies`: `[Basic]` Intro, Brief, Action, Win and
    Lose (`x` for none; Win2-4 are only written, never played).
    `at_start` is Start_Scenario's order: below mission 20 the intro
    (not for Nod's first mission) and, unless replaying, the briefing;
    from 20 the briefing; then the action movie.
  - td-game (`movie.rs`): movies are decoded on a thread, shown at the
    interface's scale over black (the cursor hidden), with the sound
    through the mixer's new movie track (stereo-capable, resampled, its
    position the clock the frames follow; the wall clock for a silent
    movie or if the two drift apart by half a second). Escape skips
    (`BreakoutAllowed` is true); M mutes. A movie missing from the data
    is skipped, as Play_Movie skips a file it can't find.
    - A mission starts with its movies; the briefing box only follows
      when there is no briefing movie (NEWMENU's Restate_Mission for a
      missing `BriefMovie`). `--no-briefing` skips both.
    - After the banner, the win movie, then the score screen (Do_Win);
      the lose movie, then the replay question (Do_Lose). A replay plays
      the intro and action movies but not the briefing.
    - Checked in the window: SCG01EA's GDI1 and LANDING (549 frames in
      36.6 s, 156 in 10.4 s: 15 a second), then the mission; on SCG02EA
      with Nod's forces taken out, FLAG then the score screen; with
      GDI's taken out, GAMEOVER then the replay box.
  - Not yet: the fade to black before a movie, and the endings.
  - GDI's first mission, named on the command line, plays its briefing
    movie (GDI1), as the Remaster does. The 1995 Start_Scenario leaves it
    out there (`Scenario > 1 || Whom == HOUSE_BAD`), as choosing a side
    has just played it; a new game begun from the menu follows that rule
    (see the front of the game, below).
- **Music (2026-12-10):**
  - `td_assets::theme`: THEME.CPP's ThemeClass. The 37-piece table (file,
    first mission, length, normal play, variation, repeat), `Score` and
    `Pending`, `Queue_Song` (only when nothing else is queued; the
    current piece fades), `AI` (once the piece has stopped, the queued
    one; then `THEME_PICK_ANOTHER`), `Next_Song` (the same again for
    WIN1, MAP1 and VALKYRIE; else the next allowed piece in the list,
    wrapping round), `Is_Allowed` (in the data and in normal play) and
    `From_Name` (the file name; the full-name match isn't ported).
    - Options as CONQUER.INI's defaults: music volume 0xFF, no repeat,
      no shuffle. Shuffle (offered later) draws on a generator of its
      own: the 1995 game uses `Sim_Random_Pick`, but the DLL the
      simulation follows never plays music, so drawing on the sim's
      numbers would part it from the oracle.
    - From `THEME_PICK_ANOTHER` the original counts up through
      `THEME_NONE`, reading before the table; that entry is taken as not
      allowed, so the first pick is the first allowed piece.
  - The mixer's music track: one piece, linear fade to silence over a
    second (Fade_Sample with `THEME_DELAY`), then it stops; the gain is
    the music volume (M mutes it with the sounds).
  - `GameData` also opens `CD3/SCORES.MIX`: the Covert Operations pieces
    (the eight `*226M`), which come first in the list and so are the
    first pick. All 29 other pieces are in `CD1/SCORES.MIX`; ROUT and
    HEART (variation-only) aren't in any.
  - td-game (`music.rs`): pieces decode on a thread (about 0.3 s each in a
    dev build). Where the original queues:
    - Start_Scenario: each `Play_Movie` queues silence (the movie there
      or not), the action movie the mission's `[Basic] Theme`
      (`TransitTheme`; every campaign mission says `No theme`), and
      without one `THEME_AOI` follows; from mission 20, AOI only after
      the briefing box (NEWMENU).
    - Main_Loop: no piece ever started, so pick another.
    - Do_Win and Do_Lose: the win and lose movies' `Play_Movie` fades it.
    - The score screen (Presentation) queues WIN1 at its start and
      silence at its end (GDI's after the fade to black, Nod's before);
      the map, MAP1 and silence. Through `Host::theme`.
    - `AI` isn't run while a movie plays (VQ_Call_Back doesn't call
      Call_Back), so the queued piece starts after it.
    - Checked in the window: SCG01EA's AOI starts as LANDING ends, and
      after its 166 s CCTHANG follows; a win fades it for FLAG, then WIN1 (again
      after its 40 s) on the score screen and MAP1 on the map; a loss
      fades it for GAMEOVER and the replay box is silent, as in 1995
      (nothing is queued until the mission starts again).
  - Not yet: the music options (volume, shuffle, repeat, a track list),
    the variation playlist.
- **Recording a game (2026-12-10):**
  - `td-game --record FILE` writes the orders carried out each tick as a
    command log (the format `td-headless run --commands` and the oracle
    driver play), one file per mission played: FILE, then `-2`, `-3` and
    so on beside it for the next mission or a replay. Each starts with a
    comment naming the scenario and how to replay it, and saying when it
    won't replay exactly (money carried over from the last mission, a
    `--seed` other than 1). Lines are appended as they happen, so a
    crash or a quit keeps what was played.
  - `tools/oracle/compare.py --commands FILE SCENARIO` plays such a log in
    both engines.
  - Checked: td-game played back a log with `--commands` and recorded it
    with `--record`, and the recording matched the input line for line;
    compare.py with the recording matched the real game through tick 700.
  - Prompted by a report that Nod's riflemen and turrets in SCG01EA
    weren't firing back. A log walking GDI's riflemen up to the damaged
    turret and the MCV towards Nod's riflemen showed both firing, and
    matched the real game through tick 700. Riflemen (2-cell range) on
    Guard and Area Guard don't go after what's merely in sight, and the
    damaged turret is usually sunk by the gunboat within the first 200
    ticks.
- **The front of the game (2026-12-11):**
  - `td_formats::pcx`: 8-bit PCX (Read_PCX_File): runs are bytes above
    192 (192 itself is a pixel, as Westwood's reader has it), lines
    padded past the width dropped, the 768-byte palette at the end taken
    down to 6 bits. HTITLE.PCX (640×400, in `UPDATA.MIX`) decodes.
  - `td_assets::front`, as shows (`Host`), run in td-game on the score
    screen's thread runner (generalised: `start_show`, an `Outcome`):
    - the title fading in from black over half a second
      (`FADE_PALETTE_SLOW`), its palette brightened as SetPalette does;
    - Main_Menu (NEWMENU): Dialog_Box at (170, 0, 304, 272) with
      Draw_Caption's filigree, TextButtonClass buttons 250×18 at x 196
      from y 50, Exit 126 wide at x 256; the step 30, or 26 with the
      Covert Operations (`EXPAND.DAT` is in the data, so New Missions
      shows). Up and Down light the next button round (New Missions
      only when it's there), Return presses the lit one, a click any.
      The dialog texture is BTEXTURE frame 0 (`InMainLoop` false);
      `ui::dialog_box`, `ui::text_button` and `message_box`'s
      `in_main_loop` came out of this.
    - `BONUS_MISSIONS` is defined in the source, but its label
      (`TXT_BONUS_MISSIONS`, 749) is "C&C Outtakes Credits Theme" in the
      shipped CONQUER.ENG, and the strings it would need (750 on) aren't
      there: the data is from a build without that button, so the menu
      is the seven-button one (`ystep` 15×2, and Up and Down reach Exit,
      which the eight-button build's wrapping at 6 doesn't).
    - Choose_Side: CHOOSE.WSA onto the scratch page a frame every 3
      ticks, its rows 22–177 copied to the picture, stretched through
      SIDES.PAL; STRUGGLE.AUD at volume 64 started again when it ends or
      after 0x3F ticks; the three names typed out in `_yellowpal`,
      `_redpal` and `_graypal`. One key taken per loop; a click with y
      in 96–300 picks GDI (x 36–296, stopping on frame 0, GDI_SLCT) or
      Nod (x 320–600, frame 14, NOD_SLCT); it runs on until the globe
      reaches that frame and the speech is over, then rows 180–199 are
      wiped.
    - Checked headless (`td-headless front --at TICKS --click
      TICK:X,Y|up|down|return`): the menu against the source's layout,
      the choice of side for each side.
  - td-game (`front.rs`), when no scenario is named:
    - start-up: LOGO (Play_Intro(true)), then the title fading in and
      MAP1 queued (Select_Game); the first time (no `PlayIntro=No` in
      `CONQUER.INI` in the user's data folder, which is then written, as
      STARTUP.CPP does whether or not it played), INTRO2 then straight to
      choosing a side (`Special.IsFromInstall`).
    - Start New Game: the music fades (Theme.Fade_Out), the choice of
      side, then `Campaign::new_game` has the campaign load SCG01EA or
      SCB01EA (scenario 1, east) with nothing carried over, and the
      mission starts with the side's briefing first (GDI1, or NOD1PRE)
      and `at_start`'s 1995 rule (`chose_side`: no second GDI1).
    - Intro & Sneak Peek: INTRO2, TRAILER, SIZZLE, SIZZLE2, CC2TEASE (as
      many as the data has; the two SIZZLEs aren't), then MAP1 and the
      title fading in again.
    - Exit Game: the music fades, the menu fades to black over half a
      second, and the game quits.
    - New Missions, Internet Game, Load Mission and Multiplayer Game put
      up a message box over the title ("Not available yet.").
    - Each show's last picture stays up until the next show, movie or
      mission replaces it, so the map never shows between them.
    - Checked in the window: LOGO (418 frames in 27.9 s) then the menu
      with MAP1; a first run, INTRO2 (1934 frames in 128.9 s) then the
      choice of side and `CONQUER.INI` written; and, through a temporary
      hook choosing a side at start-up, GDI1 then LANDING then SCG01EA,
      and NOD1PRE then NOD1 then SCB01EA, AOI after each. Keys and clicks
      in the window weren't tried here (no way to send them).
  - Not yet: the attract mode after the menu's timeout, the version
    number in the corner, ATTRACT2.CPS between the trailers (not in the
    data), Escape being refused during a first run's introduction
    (`BreakoutAllowed`), and the mouse hidden until the side names have
    typed out.
- **The endings (2026-12-11):**
  - Do_Win, for GDI's fifteenth mission or Nod's thirteenth
    (`finale::is_last`), goes to td-game's finale (`finale.rs`) in place
    of the score screen and the map:
    - GDI_Ending: GDIFINA, or GDIFINB if `TempleIoned`; the score screen
      (Score.Presentation, the hall of fame kept as after any win);
      GDIEND1 or GDIEND2; TRAILER; CC2TEASE.
    - Nod_Ending: the score screen; NODFINAL; the choice of target; the
      target's NODEND1–4; TRAILER; CC2TEASE.
    - Then back to the title (`GameActive = false` returns to
      Select_Game: MAP1 and the title fading in). Started on a named
      mission, the game quits instead.
  - `td_assets::finale::choose_target`: SATSEL.CPS (320×200) shown in
    SATSEL.PAL as it is: Set_Palette copies the palette before
    Increase_Palette_Luminance brightens it, and the brightening only
    feeds the blending table, which is shipped (SATSELIN.PAL).
    KANEFINL.AUD and LOOPIE6M.AUD start together at volume 128, the loop
    started again when it ends (checked only while no key is waiting).
    Keys and clicks are thrown away while Kane speaks; then
    `TXT_SEL_TARGET` (675) types out at (0, 180) in `_tanpal`, and a
    click with y in 44–354 picks: 1 top right (also the default), 2 top
    left, 3 bottom left, 4 bottom right (x below 320, y below 200; the
    middle lines go right and down). The words are wiped from rows
    360–398 and the picture stays up for the movie (`PreserveVQAScreen`).
  - `World::temple_ioned` (BUILDING.CPP Take_Damage): set whenever a
    building is destroyed, true only for the temple by `WARHEAD_PB`, so
    it is the last building's. The original's is a global that outlives
    the mission; here it starts false with each one, which changes
    nothing, as GDI's last mission destroys buildings. The ion cannon
    itself isn't ported, so for now it is never true.
  - The score screen's loading and the hall of fame's keeping were
    factored out (`score::score_screen`, `keep_fame`) for the finale;
    `ShowDone` says whose show ended (the front's or the finale's).
  - Checked headless (`td-headless finale --at TICKS --click TICK:X,Y`):
    a click during Kane's words ignored, one after picking target 4,
    LOOPIE6M played six times in 1,301 ticks. Checked in the window,
    through a temporary hook starting at each step: GDIFINA; the score
    screen for each side (Nod's first, with WIN1); the target screen;
    after the score screen, GDIEND1 for GDI and NODFINAL for Nod; target
    3 playing NODEND3; the end going back to the title with MAP1, or
    quitting. Clicks in the window weren't tried (no way to send them).
  - Not yet: ATTRACT2.CPS before each trailer (not in the data), the
    mouse hidden until the words have typed out, and the fade to black
    before each movie (as for all the movies).
- **Bevy draws the map (2026-12-11):**
  - The reference renderer split into parts both painters share, and still
    drawing the same pixels (40 frames of campaign and test maps compared
    byte for byte with the last commit's): `render_ground` (the cells of a
    region, the cells around it drawn too so their overlay reaches in),
    `scene` (everything over the ground in drawing order: `Draw::Shape`,
    and `Draw::Rect` for the selection's health bars and corners), and
    `shroud_at` (`Clear`, `Edge(frame)`, `Black` per cell). A test draws
    four maps (temperate, desert, winter) in 8×8 chunks without their
    objects and checks every chunk against the full redraw.
  - td-game's `render.rs`: ground chunks over the playable area, drawn
    again when a cell's template, smudge or overlay changes (hashed with
    the cells around it); shroud chunks over the whole map (black outside
    the playable area, so nothing shows past its edge), drawn again when
    any cell's shroud changes; the scene on a pool of sprites, each
    shape's frame made into an image once per house colours and shadow;
    the placement marks over the shroud. `--classic-drawing` keeps the
    whole-picture path. The map picture's size, which the cursor, clicks,
    radar and sound read from its image, comes from `MapSize` now.
  - Translucency: `TranslucentTable::fade_of` gives a translucent colour's
    target and strength. The strength is measured on the palette when the
    table is built, not taken from the fraction asked for: the original's
    fading tables only pick from the palette's last 16 colours, so the
    darkest shroud (asked for 250/256 toward black) ends up about three
    quarters of the way. Bevy blends these sprites in the palette's own
    light (checked: an alpha corrected for linear light came out far too
    dark), so the alpha is the measured strength. The shroud's edge then
    matches the original's brightness in the window, without its olive
    tint.
  - Gliding: each part of each object (an aircraft's shadow and body
    apart) is drawn between where it was at the last tick and the one
    before, by `Time<Fixed>`'s overstep; a step of more than 48 pixels
    is a jump and doesn't glide. Paused, over, or between missions,
    everything is where it is.
  - Per tick in the debug build: about 0.2 ms for the chunks and the
    sprites together, against about 6 ms for the whole picture. Both hold
    60 frames a second here; the headroom is for larger windows, zoom and
    HD art. The sidebar was already drawn only when something on it
    changes (once a tick, for the radar).
  - Not yet: things past the playable area are hidden by the shroud
    chunks but not clipped as the original's view was; zooming at 1.5×
    can put a sprite's edge between screen pixels.
- **Saving and loading (2026-12-11):**
  - The whole `World` derives serde. References into the static tables
    are saved as their places (`td_sim::save`: `InTable` for building,
    vehicle, infantry and aircraft types; `Product` and `MemberType` as
    `SavedType`), and arrays longer than serde's 32 as lists. Heap slots
    and object references were numbers already, so nothing else changes
    shape.
  - `td_assets::save`: `SAVEGAME.NNN` files hold a header line, a line of
    JSON with what the list shows (`SaveInfo`: description, scenario,
    number, side, format), then gzipped JSON of `SavedGame` (seed,
    carried money, ticks, the world, and the view's place). A save is
    written beside its file and moved over it. Loading reloads the
    mission's art through `load_mission` with the saved seed and carried
    money, which also rebuilds the copy Restart starts from; then the
    saved world takes the fresh one's place. `FORMAT` marks saves this
    build can load; others are listed "(old)" and refused, as the
    original did. About 40 KB a save.
  - Checked: `a_saved_game_plays_on_as_it_would_have` saves SCG08EA and
    SCB05EA after 6000 ticks and FIGHT.INI mid-battle (shots in the air),
    reads each back equal, and plays both copies 1500 ticks more: equal
    again. `the_options_menu_saves_and_loads` drives the menu with
    scripted clicks and typing.
  - `td_assets::options`: GOPTIONS.CPP's Options menu, LOADDLG.CPP's Load,
    Save and Delete dialogs (with LIST.CPP's list box and its SLIDER.CPP
    scroll bar, EDIT.CPP's description box), Restate_Mission, the abort
    box (CCMessageBox now has its third button) and Do_Restart's box.
    `td-headless options` runs them without a window. The 1995 message
    box returned a `bool`, so Cancel in the abort box restarted the
    mission as Restart did; this follows the Remaster's `int`. Not
    ported: the version number in the Options box, dragging a list's
    thumb, and Game Controls (it says so).
  - td-game: the Options tab, Space or Escape open the menu over the paused
    game (`start_overlay`: colour 0 see-through, no black behind). Abort
    says "Battle control terminated" and goes back to the main menu (or
    quits, with a scenario named). The main menu's Load Mission and
    `--load N|PATH` go through `Campaign::load` and `advance`, as a
    mission does, then straight into the game with whatever music comes.
  - Known gap, reported while this was built: engineers can't capture
    buildings (`click.rs` turns their attack into nothing; Mission
    Capture isn't ported).
- **Game Controls (2026-12-11):**
  - `td_assets::settings`: the `[Options]` of `CONQUER.INI` (game speed,
    scroll rate, brightness, colour, contrast, tint, the two volumes,
    shuffle, repeat, and the options with no dialog kept as read), read
    with Load_Settings' defaults and written keeping the rest of the
    file. Brightness and contrast are written as the sliders' values: the
    original wrote its internal 64 to 192 and read it back as a slider
    value, so they crept on each start. `adjust_palette` is
    Adjust_Palette with Vanilla-Conquer's HSV conversions; the middle
    settings change no colour by more than a step.
  - `td_assets::controls`: GAMEDLG.CPP's Game Controls, VISUDLG.CPP's
    visual controls and SOUNDDLG.CPP's sound controls (the music list
    with its tab stops, stop and play, shuffle and repeat, the volume
    sliders with the bleep), over standalone SLIDER.CPP/GAUGE.CPP sliders
    that step beside the thumb and drag by it (`Key::Hold`,
    `Key::Release`). As in 1995, the speed and scroll rate take effect
    only when a button is pressed (Escape keeps them), the sliders can't
    reach setting 7, and the sound controls go back to the Options menu.
    Changed: a click beside a visual slider's thumb moves the palette
    too (the original moved only the thumb). Left out: the "no sound
    card" box, and the sliders' plus and minus buttons (their shapes
    aren't in the data, so the original had none either).
  - td-game (`prefs`): the settings load at the start and are written
    when the Options menu closes, if the controls changed them. The
    speed sets the tick rate (`[` and `]` change the setting too;
    `--speed` overrides it for the run); the scroll rate the edge
    scroll's fastest step; the volumes, shuffle and repeat the mixer and
    the music. The visual controls adjust the theater's palette (kept as
    loaded in `Game::base_palette`): the map is drawn again in it, and
    the sidebar, the cursor and the dialogs over the game follow. Movies
    and the shows have their own palettes, as in the original.
  - Checked: settings round-trip through the file with its other
    sections kept; `td-headless options` drives Game Controls and both
    dialogs (drags, steps, toggles, Play); in the window, a raised
    brightness in the file and a mid-game change both brighten the map,
    sidebar and cursor. The front's first-run note (`PlayIntro=No`) now
    keeps the file's other sections.
- **Engineer capture (2026-12-11):**
  - td-data: `BuildingType::is_captureable`, from BDATA.CPP (regenerated
    with `tools/gen_buildings.py`; only the new field changed).
  - td-sim `capture`: BuildingClass::Captured (the announcement by the
    old owner's side; power, drain and Tiberium storage moved, what no
    longer fits going to the new owner as Harvested; whatever is inside
    captured with it; a contact in radio contact captured only if it
    answers RADIO_NEED_TO_MOVE with ROGER within 0x40 of the docking
    point, else told to run away; factory counts; the bib disowned and
    re-made for the new owner; Grand_Opening(true), which gives no free
    harvester or helicopter; Look) and TechnoClass::Captured ("Player
    Enters", Record_The_Kill(NULL), Detach_All, the new house).
  - Buildings keep `is_captured` and their own `act_like`, set as the
    constructor sets them (an airstrip or Hand of Nod not Nod's acts like
    Nod and counts as captured; the same for GDI's weapons factory and
    barracks). Who_Can_Build_Me and Update_Buildables use the building's
    `act_like`, so a captured Hand of Nod trains Nod's soldiers. A
    captured building drops debris survivors with odds 8 rather than 2,
    lets out half the crew when sold, and a captured construction yard
    gives no engineer. Save format 2.
  - What can be taken is the Remaster's `Can_Capture`: a capturable type
    not being sold, or any computer building with a "Cap=Win/Des=Lose"
    trigger. The 1995 code had no such check, and its engineers only went
    for a building on their own before mission 13 (never the advanced
    communications centre). The oracle (the DLL) follows the Remaster, and
    SCG36EA's Nod engineers part from it at tick 10 with the 1995 rule.
  - The engineer: InfantryClass::What_Action's ACTION_CAPTURE (another
    house's building it can capture; an empty transport helicopter),
    priority 4 and the
    MOUSE_ENTER cursor (frames 119-121, small 148); FootClass's
    Active_Click_With; InfantryClass::Assign_Target (an engineer with no
    destination heads for a capturable building it's given);
    InfantryClass::Mission_Attack and FootClass::Mission_Hunt (an engineer
    goes to capture); FootClass::Mission_Capture (Capture and Sabotage);
    Can_Enter_Cell's capture cases; THREAT_CAPTURE in Evaluate_Object;
    Per_Cell_Process's capture on reaching the building, after which the
    engineer is deleted (`infantry_per_cell_process` now says whether the
    soldier is still there), where the Remaster first gives up a
    building that can no longer be taken.
  - Fixed: two checks compared the engineer's name with "E7" (its C++
    enum), but its INI name is "E6", so a computer engineer never looked
    for a target.
  - Checked: unit tests (a click captures a power plant: owner, power,
    bib, the announcement, the engineer gone; a captured Hand of Nod
    builds Nod's soldiers for GDI; a hunting Nod engineer captures; Nod's
    own barracks counts as captured), and three new oracle maps
    (`CAPTURE`, `CAPHUNT`, `CAPPAD`) matching the game tick for tick,
    sounds included. The full sweep at 1,000 ticks: 128 of 135 maps
    match (127 before), with no new differences; SCG36EA
    (engineers in an "Attack Base" team) now matches for all 1,000 ticks,
    where it parted at tick 10. SCG41EA now parts at tick 8 on something
    else: the player's rocket launcher fires before a Nod light tank does
    (not looked into yet; SCG12EA's difference is also a rocket
    launcher's).
  - Not ported yet: Rambo's sabotage, which shares the mission.
- **Night lighting, an opt-in extra (2026-12-11):**
  - td-game `lighting`: a post-process on the map camera (Bevy's
    `FullscreenMaterial`, in the 2D post-process stage), so the sidebar and
    tabs are untouched. `gather` collects this frame's lights from the
    world in map pixels: animations by name (muzzle flashes GUNFIRE,
    MINIGUN, SAMFIRE; hits; explosions and napalm, fading as they play;
    flames and fires, flickering), rockets and shells in flight, a
    soldier's rifle at its launch frame, buildings (dimmed and flickering
    when the house's drain exceeds its power; a third of civilian
    buildings), and Tiberium (a light per 3×3 patch). Only lights from
    cells the player has mapped count, and the shader only multiplies, so
    the shroud stays black and nothing hidden shows (unit test). The 128
    strongest on screen go to `lighting.wgsl` as a uniform array.
  - Looks: night (blue moonlight with little colour, full colour where
    lit), night vision (amplified luminance in phosphor green, grain at
    10 Hz, vignette, flare), and a banded variant (light per map pixel, in
    steps). `--lighting off|night|night-vision`, `--banded-light`; `L` and
    Shift+`L` while playing. Not saved between games yet.
  - `--frames DIR --frames-from T --frames-to T` saves a screenshot after
    each tick (with `--frames-look X,Y` and `--frames-switch T`), for dev
    log clips: a command log makes a run repeatable tick for tick.
  - Not yet: the Obelisk's beam (not drawn at all yet), a filter back to
    the theater's 256 colours.
- **Flares, an opt-in extra (2026-12-11):**
  - td-sim `flare`, apart from the ported code: `Command::Flare(cell)`
    (`flare CELL` in command logs) has the nearest selected, ready
    `FLARE_UNITS` unit (JEEP, BGGY) within `FLARE_RANGE` (10 cells) send a
    flare: 22 ticks' climb, 300 ticks' hang, `FLARE_RELOAD` 675 ticks
    (`Unit::flare_ready`). The wind is the scenario's (from the CRC),
    swinging ±32 facings over four minutes; drift is kept in sixteenths
    of a lepton. All integer; no original state or random numbers are
    touched. `World::flares` and `Unit::flare_ready` are `serde(default)`,
    so format-2 saves still load. Tests: range, reload and burn-out; a
    flare changes nothing else in the world over 200 ticks. SCG01EA's
    playthrough gives the same digest every tick as before.
  - td-game `flares`: `F` aims (with night lighting on and a launcher
    selected): range circles by gizmo (white ready, red reloading, a
    reload clock on the unit), the air strike cursor (MOUSE.SHP 88-95) or
    no-move; left click fires (Shift keeps aiming); right click, Escape
    (before the Options menu) or `F` stops. Drawn as a sputtering point
    and smoke puffs; the flight path, in floats, is td-game's. `lighting`
    adds a light under each flare (radius 9 cells at the pop down to 4,
    sputtering in the last tenth) and a glow round it; the player's own
    light the ground anywhere, others' only over mapped cells.
  - `--frames` now pauses the game while each screenshot saves and keeps
    the camera on `--frames-look` (ordered before the camera clamp, which
    it shook against). tools/clips holds the dev log clips' command logs.
  - Next: optional night rules (units see less at night; unseen enemies
    hide even on mapped ground; a flare reveals what's under it), then
    moving shadows from flares.
- **Fog of war, an opt-in rule (2026-12-11):**
  - td-sim `fog`: `Rules { fog }` on `World::rules` (`--fog`; a `rules
    fog` line in a command log; kept in saves, `serde(default)`).
    `refresh_sight` runs at the end of each tick, only with fog on: a bit
    per cell (`World::sight`) for what the player's units, soldiers,
    buildings and aircraft see, each `max(sight_range, min(weapon reach,
    FOG_REACH = 5))` cells (at least 1), plus each burning player flare
    (9 cells at the pop down to 4); cells under a flare are mapped
    (`map_cell`, so their triggers spring as usual). Enemy buildings in
    sight get `Building::fog_seen`.
  - Effects, all for the player's side only (the computer still sees
    everything): `close_object` skips what the player doesn't know
    (`player_knows`: seen, or a building seen before); `techno_can_fire`
    returns `Range` for an unseen target (so attackers close in);
    `evaluate_object` skips unseen threats. td-assets' `scene` and the
    radar leave out what the player doesn't know.
  - td-game `fog`: a 1-pixel-a-cell layer (60% black, linear sampling for
    soft edges) just under the shroud, and `FogMemory`: enemy buildings
    out of sight drawn from their items when last in sight (destroyed
    ones too, until their ground is seen again).
  - Tests: no sight is worked out without fog; a rifleman sees 2 cells;
    hidden soldiers can't be clicked; a building once seen is
    remembered; a flare lights up a hidden soldier and maps his cell.
    With fog off, SCG01EA's playthrough gives the same digest every tick.
  - Choices to revisit: muzzle flashes and explosion light still show in
    the fog (the units firing don't); following an attack target into
    the fog moves towards where it really is.
- **Night rules, opt-in (2026-12-11):**
  - `Rules::night` (`--night`, `rules night`) and `Rules::night_vision`
    (`--night-vision`, `rules night-vision`) bring the fog with them and
    start the matching look (`L` changes only the look).
  - `fog_sight` gives (now, by day): at night the player's units,
    soldiers and aircraft see half their daylight range (three quarters
    with goggles), at least 1; buildings see as by day while their house
    has the power. As the fog already stops shots at what isn't seen,
    weapon reach at night is in effect cut to sight.
  - Flares (anyone's) light the ground `Flare::light` cells round, 7 at
    the pop down to 3; lit cells are seen by any of the player's side
    whose daylight range reaches them, and mapped. (Before this, under
    fog, a flare showed its whole 9-cell footprint; the fog clip was
    recorded that way.) The night look's flare light uses the same radius.
  - The sim's own mapping still uses the original's sight ranges, so at
    night units map dimmed ground a little beyond what they see.
  - Shots give shooters away (with any fog): `techno_fire_at` notes the
    computer's side's shots (`World::flashes`, `FLASH_TICKS` = 30);
    `refresh_sight` puts a shooter within `FLASH_RANGE` = 10 cells of any
    of the player's side in `World::glimpsed` (seen, not in plain sight).
    `fog_allows` lets the player's side fire at what it sees or at
    buildings it remembers (`player_knows`); `fog_spoils_aim` makes shots
    at anything not in plain sight the original's inaccurate ones.
    Tests: a hidden turret that fires is glimpsed, may be fired back at
    with spoilt aim, and stays a target once remembered; nothing of this
    without fog.
  - Next ideas: suppression (soldiers under fire go to ground and fire
    less), since done (see below); the computer's side under the same
    rules.
- **Extras in the Options menu (2026-12-11):** td-assets
  `controls::extras_dialog`, offered when `Controls::extras` is set (td-game
  sets it; td-headless's `options --extras`): an Extras row under Abort
  Mission (the box 22 pixels taller), and a dialog in the original's style
  with Look (day, night, night vision), Fog of War and Night Rules (off,
  night, night vision), a help line for the lit row. Each change goes to
  the game (`Host::extras`): the look at once; the rules as
  `Command::Rules` for the next tick (`TICK rules fog night` in a command
  log, `rules none` for none), and for the missions after. The choices
  are kept in `extras.ini` in the user's data folder, apart from
  `CONQUER.INI`; at launch, a command log's rules and the flags win over
  them. Tests: the log form round-trips and changes the world's rules;
  night rules bring their look; `extras.ini` reads back.
- **Force fire (2026-12-11):** Ctrl and a left click, ported (it had been
  left out with the other keyboard modifiers): `World::force_fire` is set
  while a click or the cursor is worked out, as the original reads the
  keyboard there (td-game passes Ctrl to `World::hover`, and sends
  `Command::Fire(cell)` / `Command::FireAt(object)`, `fire CELL` and
  `fire KIND ID` in a command log). `TechnoClass::What_Action`: on an
  object, anyone's is attacked; on a cell, a soldier, vehicle or aircraft
  with a weapon attacks the ground if it's open or a wall the weapon
  breaks (not tiberium, which is a move), and `Active_Click_With` gives
  the attack. The oracle driver holds Ctrl through
  `INPUT_REQUEST_SPECIAL_KEYS`; `FORCE.INI` matches for 400 ticks. Not
  yet: Alt (force move), Ctrl+Alt (guard area), Shift's toggling in the
  sim. Test: the cursor and the orders, with and without Ctrl.
- **Suppression and return fire (2026-12-11):** opt-in, not in the
  original.
  - `Rules::suppression` (`--suppression`, `rules suppression`, Extras'
    fourth row, `suppression=on` in `extras.ini`), td-sim `suppress`:
    a bullet's landing (`bullet_ai`, after `explosion_damage`) raises the
    fear of the shooter's enemies' soldiers within `SUPPRESS_RANGE` (two
    cells) to at least `FEAR_PINNED` (3 seconds). A frightened soldier is
    pinned (`is_pinned`): he lies down even on the move (crawling, as with
    the original's defender advantage off), fires half as often (rearm
    doubled) and inaccurately. Both sides; not vehicles. Test: a near miss
    pins the enemy, not the shooter's side, not one too far, not without
    the rule.
  - Return fire at the last known spot (with any fog): `blind_fire_ai`,
    after `refresh_sight`, turns a player's soldier or vehicle whose target
    has gone out of sight on the target's cell, for `BLIND_SHOTS` = 3
    inaccurate shots (`World::blind`), then lets it go (it waits for
    something it can see, rather than walking into the dark after it).
    Test: a lost target draws three shots where it was, then none.
  - The SCG01EA playthrough still matches the oracle to tick 3000; with
    suppression, Nod holds out longer (5 left at tick 2750 against 0).
  - What glows shows through the fog: `in_plain_sight` counts an
    animation (explosion, fire, muzzle flash) or a shot in flight as seen
    on any ground the player has mapped, as the night lighting already
    lit the map with them (the user saw the gunboat's rockets light a
    fogged turret with no blast drawn). td-game's `FogMemory` forgets a
    building as soon as it's gone (destroyed, or sold), rather than
    keeping it until its ground is seen. Test: an explosion on a fogged
    turret's mapped ground shows, one on unmapped ground doesn't.
- **Shadows from flares, a look (2026-12-11):** td-game `shadows`, with
  the night look. For each map sprite of a tree, soldier, vehicle or
  building near a burning flare, a black translucent copy of its picture
  on the ground (z 0.9), skewed away from the flare: tall things (trees,
  soldiers) by `(foot − flare ground) / flare height` per pixel of
  height (at most 3), flat things (vehicles, buildings) moved by that
  times their height (6 and 12 pixels). Alpha is the flare's light over
  moonlight plus it (at most 0.8), so a shadow leaves the moonlight. The
  skew is a parent (turn, scale) and child (turn) from the 2×2 matrix's
  singular value decomposition. `render` keeps each picture with a
  painted shadow (`Ghost::Shadow`) also as its solid pixels and its
  translucent ones; in a flare's light the sprite shows the solid part
  and the painted shadow is drawn apart, fading as the flare's shadow
  darkens. Tests: the decomposition rebuilds its matrix; a soldier south
  of a flare casts his shadow south.
- **Remastered art, step 1 (2026-12-11):** opt-in (`td-game --art
  remastered`), the classic art staying the default; nothing of EA's art
  is in the repository, it's read from the player's install.
  - td-formats `meg` (Petroglyph's MEG archives, format 3 and 1, index
    only), `zip` (stored and deflated files), `tga` (true colour, plain
    and packed, either row order) and `dds` (DXT1, DXT3, DXT5 and plain
    32-bit). Tests on bytes made up in the tests.
  - td-assets `remaster`: `RemasterArt::find` looks above the classic data
    folder for `TEXTURES_TD_SRGB.MEG`. A shape's frame is its classic
    file's name and frame number: a theater's terrain DDS
    (`TERRAIN\TEMPERATE\T01\T01.TEM-0000.DDS`) or a ZIP's TGA
    (`UNITS\MTNK.ZIP`, `STRUCTURES`, `VFX`, and `COMMON\VFX` for the
    rotors) with its `.meta` crop of a canvas that is the classic frame
    scaled by 16/3 (128 pixels a cell against 24), corners together.
    `ground` draws a chunk's cells (template by icon, smudge, overlay
    centred by the classic shape's size) at 128 a cell, the classic art
    scaled up wherever the Remaster has none. House colours: the art's
    green (hues between `CNCTDTEAMCOLORS.XML`'s bounds) shifted in hue,
    saturation and value per team, in linear light (in sRGB numbers
    GDI's shift gives orange; in linear light the gold of its radar
    colour). A classic remap names the team (`gold` GOOD, `ltblue`
    BAD_UNIT, `red` BAD_STRUCTURE, ...). Tests: the colours, the scaling,
    blending, the names.
  - td-game `render`: with the Remastered art, the ground chunks are
    1024×1024 images drawn at 192 map pixels, and a shape's sprite is its
    HD picture at 3/16 the size, placed from the classic corner by its
    crop; anything without an HD frame is drawn classic. HD images are
    smoothed (linear filtering) with a mip chain made on the CPU, colours
    weighted by alpha. A changed chunk gets a new image: Bevy copies new
    data into only a texture's biggest level, so the smaller ones it's
    drawn from kept the old ground (walls broken in the sim stayed whole
    on screen). Gliding follows the classic corner (the crop moves as a
    turret turns). The painted shadow is split off as its dark
    see-through pixels, for the flare shadows; an aircraft's shade is its
    picture in half-see-through black.
  - td-headless `hd NAME FRAME [--team T] [--png]` and `map png --hd`
    (which lists the frames drawn classic). Every campaign map's ground
    is all HD: the Remaster's step suffixes (`-00`, `-0000`), its
    `NAME.WIN` folders outside Temperate and TI8's files without the
    theater are all looked for.
  - Next: the shroud's edges (`TERRAIN\SHROUD\SHADOW-*.DDS`), animated
    water, the night look on HD, then lights inside buildings and
    per-pixel shading.
- **A bigger screen (2026-12-11):** td-game `window_state`: the window's
  size, fullscreen and the map's zoom are kept in `window.ini` in the
  user's data folder (written a second after they settle), and the game
  opens as last left; the first time, maximized. Recordings
  (`--screenshot`, `--frames`) open at the default 1280×720 and leave the
  file alone, so clips don't depend on how the game was last played.
  `map_camera` zooms from 0.5× (steps 0.5, 0.75, 1, 1.5, 2, 3, 4); `--zoom`
  starts at one. Classic art is smoothed when shrunk (linear minification,
  nearest magnification), and the HD art has its mip chains. Tests: the
  file reads back; a kept zoom takes the nearest step.
- **The hovercraft's passengers drawn (2026-12-11):** the scene draws a
  hovercraft's cargo on its deck, the first at the cell's middle spot and
  the rest at the other stopping spots (from its coordinate less half a
  cell), as the original does until they're put ashore. Drawing only:
  they were already carried. Found by the user (the hovercraft looked
  empty).
- **Soldiers boarding transports (2026-12-11):** the player's soldiers
  can be sent into an APC or a landed transport helicopter of their own
  with room (the click's `ACTION_ENTER`, ahead of capture and move; the
  enter cursor). The handshake is the original's radio traffic: the
  soldier's `Assign_Destination` calls the transport up (`RADIO_HELLO`,
  `RADIO_DOCKING`); the transport answers each half-second check-in
  (`FootClass::Mission_Enter`) by picking a cell beside it
  (`Desired_Load_Dir` with a passenger: the APC turns its door that way
  and opens it; the helicopter opens its door and takes the first clear
  cell round from the south), sending the soldier there, then tethering
  it and sending it into its own cell (`RADIO_MOVE_HERE`); reaching that
  cell the soldier says `RADIO_IM_IN`, goes into limbo and is attached.
  A soldier blocked close to the transport stops heading for it so it
  can be called; one that can't find a way gives up and guards. The
  APC's door shuts when nobody is boarding (`RADIO_TRYING_TO_LOAD`) and
  when the hold is full; a civilian aboard sends a helicopter off the
  map. A landed helicopter told to unload on a map with no
  reinforcement waypoint unloads where it is (the original's cell -1
  target, legal but nowhere; cell 0 stands in for it).
  - Pips: a selected transport shows its passengers (coloured for a
    commando, engineer or civilian), a harvester its load in sevenths, an
    armed aircraft its ammunition in fifths (`Draw_Pips`, `PIPS.SHP`;
    classic art in the Remastered look too).
  - Result: the new `BOARD.INI` (three riflemen into an APC, a rifleman
    and a grenadier into the helicopter, both driven or flown off and
    unloaded, from `BOARD.CMD`) matches the real game for 1,600 ticks;
    the other test maps and the SCG01EA playthrough still match.
  - Not ported yet: vehicles boarding (only the hovercraft carries them,
    as a reinforcement), and the player's aircraft going home to their
    helipad.
- **The player's aircraft (2026-12-11):** the helipad builds: an aircraft
  bought from the sidebar is made in limbo (`AircraftTypeClass::
  Create_One_Of`) and let out by `BuildingClass::Exit_Object`: onto a
  free pad, held by radio; with the pad taken, in from beyond the side of
  the map nearer the pad (a random row) to land by the pad (the
  building's own `Nearby_Location`, which a dump of the real game's
  aircraft showed). An aircraft's helipad may be busy and still build
  (`AircraftTypeClass::Who_Can_Build_Me` has no radio check). An
  aircraft over a friendly helipad that will take it gets the enter
  action (`AircraftClass::What_Action`, `RADIO_CAN_LOAD` asked of the
  building without side effects: `building_can_load`), and its
  `Active_Click_With` gives the order twice, as the original does.
  Attack orders, flying home when out of ammunition and rearming on the
  pad were already the computer's and work for the player.
  - A civilian flown off the map flags its house (`IsCivEvacuated`) and
    springs its "Civ. Evac." triggers.
  - Result: the new `AIRORDER.INI` (two pads with their free Orcas, a
    third bought, two attacks, one sent to a pad, a second attack after
    rearming, from `AIRORDER.CMD`) matches the real game for 3,600 ticks;
    the other test maps, the SCG01EA playthrough and the campaign maps
    (136 of 138 for 300 ticks, as before) still match.
  - Not ported yet: the repair bay (since done, 2026-12-12), the primary
    factory, and the computer building aircraft.
- **Aircraft sight (2026-12-11):** opt-in, not in the original, where
  every aircraft's sight range is 0 and nothing in AIRCRAFT.CPP looks.
  `Rules::aircraft_sight` (`--aircraft-sight`, `rules aircraft-sight`,
  Extras' fifth row, `aircraft-sight=on` in `extras.ini`): the player's
  aircraft look `AIRCRAFT_SIGHT` (3) cells around them when revealed and
  on each move into a new cell (`look`, as a vehicle does, but a whole
  look each time), and see that far in the fog (or their weapon's reach,
  if further, as before). Off, nothing changes: the test maps and the
  SCG01EA playthrough match as before. On AIRORDER, 482 cells are mapped
  by tick 1800 against 121.
- **A map editor, the terrain (2026-12-11):** `td-game --edit FILE.INI`
  (a new map with `--theater`, or a copy of a mission with `--from`).
  - The document (td-assets `editor`) is the files themselves, not a
    running game: the INI line by line (td-formats `IniDoc`, which writes
    back what it doesn't change as it was) and the `.BIN`'s cells. After
    each change the scenario is loaded from it as any scenario is (about
    5 ms) and drawn by the game's renderer, classic or Remastered.
  - Terrain pieces are put down as EA's editor does (TemplateTool.cs):
    the whole piece without its gaps, or one cell of it; strokes lay
    bigger pieces side by side. The playable area, undo and redo, and
    trying the map out in the game (a copy, in another window).
  - The panel (td-assets `editor_panel`) is drawn with the original's
    fonts, boxes and buttons.
  - `td-headless map edit FILE.INI --script EDITS` makes the same changes
    without a window, for checks (td-assets `editor::Edit`). `td-game
    --edit` takes one too (`--edit-script`), and with `--frames` saves a
    picture after each change.
  - Checked: the 98 maps in the game data that load are written back byte
    for byte (`td-headless map check`); an edited SCG01EA and new
    temperate and winter maps, with units added by hand, play the same in
    the real game for 1,600 ticks.
  - The ground is 64×64 cells, as in the original; the document keeps its
    own size for when bigger maps come.
- **The map editor, what's on the map (2026-12-11):** buildings, vehicles,
  soldiers, trees, overlays (Tiberium, walls, crates, fields), craters and
  waypoints (td-assets `editor_objects`).
  - Each is a line of the INI, changed field by field, so a trigger on it
    stays; new lines go after the section's last, so what was there keeps
    its place in the game's lists.
  - The game puts scenario things on top of each other, and silently leaves
    out what can't be (buildings outside the playable area, say). The
    editor refuses both, with the reason, for what it puts down or moves;
    what a map already has is left alone.
  - The panel's lists and the picture under the mouse are drawn by putting
    the things on an empty map and drawing that as the game does.
  - Checked: the units, soldiers, buildings and trees the editor sees in the
    game data's 98 maps are those the game loads, 10,692 of them, but for
    the two the original changes by name (`map check`). `EDITOR.INI`, two
    bases and a village made by the editor from a script, plays the same in
    the real game for 3,000 ticks.
- **The map editor, triggers, teams and the mission (2026-12-11):** a map
  can now be won and lost (td-assets `editor_script`, and `editor_form` for
  the panel's pages).
  - A trigger or a team is its line of the INI, read and written by the sim
    (`TriggerLine`, `TeamType::from_line`). Renaming or removing one changes
    everything that names it: the things and cells it's on, and for a team
    the triggers that call it.
  - "Player Enters" is noticed by cells, and by a building only when it's
    captured (as in the original), so the editor puts it only on those.
  - The Mission page lists what's missing or can't work: no way to win or
    lose, a trigger on nothing, a team with nobody in it or sent to a
    waypoint that isn't there, or an action the game doesn't have yet (the
    air strike, nuclear strike and ion cannon).
  - Checked: the 1,042 triggers and 879 teams of the game data's 98 maps
    mean the same after being written anew (`map check`; `--problems` lists
    what the editor finds wrong with EA's own). `MISSION.INI`, made from a
    script with a patrol, a raid, reinforcements and cells that set Nod
    hunting, plays the same in the real game for 5,000 ticks. A map outside
    the campaign ends after its score screen when won, and offers a replay
    when lost.
  - Next: a first mission of our own.
- **New units, the Abrams first (2026-12-11):** opt-in, not in the original.
  - `Rules::new_units` (`--new-units`, `rules new-units`, Extras' sixth
    row, `new-units=on` in `extras.ini`) only decides what the player can
    build. The types are always known by name, so a map made with them
    has them either way; EA's maps have none.
  - td-data `expansion`: types, weapons and sounds numbered after EA's.
    The tables the game uses are EA's generated ones and then these, so
    saves and scenarios keep their numbers.
  - The Abrams: 500 strength and 1,200 credits, between the medium tank
    (400, 800) and the mammoth (600, 1,500), and as quick as the medium.
    GDI's, from mission 9. Its main gun does 45 every 60 ticks from 5
    cells (the medium's 30 every 50 from 4¾).
  - Its .50 beside the main gun is for soldiers in reach (4 cells), with
    its own rate of fire and loading (td-sim `coax`): the turret swings
    onto them while the main gun reloads, and back for the next shell.
    With only soldiers about, the main gun holds its fire while they're in
    that reach. EA's units use a second weapon only when the first can't
    fire (TARCOM.CPP TarComClass::AI); theirs still do.
  - Drawn at 0.88 of the size its art was made at (td-assets `expansion`,
    `Pack::size`): as made, its hull is as long as the mammoth's.
  - The art is laid out as the Remaster's (td-assets `expansion`). For the
    classic art it's shrunk to 48x48 when loaded, into the theater's
    palette: the house's colour in the 16 the game remaps, the shadow in
    colour 4. Where a sound has several takes, one is picked with the
    sound-only random numbers.
  - Checked: with the option off, the test maps match the original as
    before.
  - Next: the MRAP, with troops in and out of its back doors.
- **Night Watch, a first mission (2026-12-11):** `missions/NIGHTWATCH.INI`,
  made by an editor script.
  - A map's own options: `[Rustydawn] Rules=night new-units` (a command
    log's words; `Rules::of_map`). They're on whatever the player chose,
    the Extras dialog says so beside them, and they aren't kept as the
    player's choice. On the editor's Mission page.
  - Found by playing it in the real game too: `Suspend_Teams` is for two
    minutes (TEAM.CPP, `TICKS_PER_MINUTE*2`); it was one here.
    `FORDS.INI`, the same map by day with medium tanks for the Abrams, is
    now a test map, the same for 9,000 ticks.
  - A computer house also makes teams by itself from what it has, of any
    type with room (`MaxAllowed`) that isn't Autocreate, and breaks up those
    of priority under 20 when its base is attacked. So a team only for
    reinforcements has `MaxAllowed` 0.
  - In the fog, the player's units that fire at where a target was last
    seen now leave that for an enemy they can see in reach.
  - The briefing, the replay question and the win or lose banner are on the
    sidebar's layer, so the night doesn't darken them. Recordings
    (`--frames`, `--screenshot`) take no mouse or keys.
  - Checked: a crude scripted player who sends everyone at Nod's base in
    the first two minutes loses; with the Abrams there, it wins.
- **Long Sight and thermal sights (2026-12-11):** `--long-sight`, the
  Extras dialog, or a map's `Rules=long-sight` (td-sim `fog`).
  - Sight by day, for both sides: three times the original's, or the main
    weapon's reach (up to 5) and 4 more, at most 10 cells. Half by night.
  - In fog or at night the computer's side has a sight of its own
    (`World::foe_sight`), and fires only at what's in it or gave itself away
    by firing; otherwise it closes in. Without Long Sight it sees everything,
    as in the original.
  - The Abrams's beam: 14 cells, 10 degrees to each side of the turret,
    by cells (`beam_around`). Idle, the turret follows the nearest enemy in
    sight in reach, or sweeps 45 degrees to each side (`scan`).
  - Drawn by td-game `thermal`: the lighting shader tints the ground in a
    beam, and others' soldiers and vehicles are brightened before it.
  - The Abrams's gun does 60 damage (was 45), and its .50 splashes like the
    guard tower's.
  - Checked: with the option off, 13 games play out as before. Night Watch is
    won in 7 of 7 runs by a crude scripted player.
- **Long Guns (2026-12-11):** `--long-guns`, the Extras dialog, or a map's
  `Rules=long-guns` (td-sim `guns`). It brings long sight with it.
  - Bullets and shells reach twice as far, up to 10 cells; missiles and
    artillery too, up to 12; grenades and the obelisk half as far again.
    Flames, teeth, the SAM site and aircraft are as they were.
  - Bullets and shells always hit in the near third of their reach, then
    less and less, down to 35 in a hundred at its end; a miss lands beside
    the target. They do twice the damage in the near third, down to the
    original's from two thirds on.
  - An attacker with such a gun closes until 75 in a hundred of its shots hit,
    firing as it goes. (Until 2026-12-12 it was half its reach. Tanks then
    stopped nearer than in 1995, and riflemen as near.)
  - Since 2026-12-12 tank shells fly 2.5 times as fast, and bullets do no more
    to a tank's armour close up than far off: riflemen who stop out of reach
    of a tank's tracks beat medium tanks 90 to 10 otherwise.
  - Time for one to kill a light tank that doesn't shoot back, sent at it
    from 3 and from 10 cells (mean of 16): light tank 47 and 58 seconds in
    1995, 22 and 42 now; medium 32 and 42, now 15 and 28; mammoth 20 and 39,
    now 7 and 29; Abrams 17 and 27, now 9 and 21.
  - Four a side, whoever waits for the other to come wins a little more
    often than before.
  - Checked against the DLL with every extra off: 71 of 72 test maps for
    1,000 ticks (`ROCKET.INI` ends at 504, as before), SCG01EA's playthrough
    for 3,000, and 67 of 71 campaign maps for 1,000. The other four
    (SCB11EA, SCG12EA, SCG41EA, SCJ01EA) part at the same ticks as in
    3bf978d, from before the first of the extras' rules.
- **The rocket soldier (2026-12-12),** with Long Guns, on both sides (td-sim
  `rocket`):
  - Standing still for three seconds he lies down and sets up: he reaches 12
    cells (4 in 1995), does 90 damage (30) and reloads in ten seconds (four).
    At night he has a thermal sight 12 cells long. Walking packs it all up.
  - Not set up, he fires from the shoulder: 5 cells, 45 damage, and half miss.
  - Enemy shots landing within a cell and a half shake him for two seconds: he
    can't begin to set up, and half his rockets miss.
  - On soldiers within three cells he uses a weak sidearm.
  - His aimed rocket is guided. The original's missiles leave the way the
    soldier faces, one of eight, turn slowly, and go off where the target was
    when they were fired: from ten cells they all missed a moving tank.
  - The Abrams's .50 no longer splashes, in any setting.
  - Checked: with the option off, 16 games play out as before, and 72 of 73
    test maps match the DLL for 1,000 ticks.
  - Fixed later the same day: at soldiers his aimed rocket wasn't guided, and
    from some angles every one missed, for ever. It flies straight at them
    now, and one in four hits.
- **Whom to shoot first (2026-12-12),** with Long Guns, on both sides (td-sim
  `choice`):
  - The original's choice: a target is worth its gun's damage, reach and rate
    of fire, plus a reward for its type, the same to whoever looks. Of those
    in range it takes the last one found, not the best, and keeps to it.
  - The new choice ranks what's in range by the harm it does (how much, in
    money, of what it's aiming at it would destroy in a minute, with its
    weapon against that armour at that distance) over the time it takes to
    kill. So a tank takes on a rocket soldier before a buggy. What does no
    harm comes last.
  - Once a second everyone looks again, and changes over to something half as
    bad again as its target. The player's units do so only on guard: orders
    stand. The computer's attackers stop for what can hurt them on the way,
    and their team lets them finish.
  - The Abrams's main gun leaves soldiers to the .50 while there is anything
    else that does harm, and the .50 takes the worst soldier, not the
    nearest.
  - Aircraft, the SAM site, and searches of the whole map (whom a hunter goes
    for next) are as they were.
  - Checked by giving it to one side only: in the 21 mixed battles that side
    won 2,545 of 4,032 by day and the other 1,455; in combined arms, Nod with
    it won 85 in 100, and without it 2. It costs something too: four light
    tanks and two rocket soldiers attacking two Abrams that hold their ground
    stop to fight what they meet first, and win 15 in 100, not 26.
  - With the option off, 17 games play out as before, and 72 of 73 test maps
    match the DLL for 1,000 ticks.
- **The sidebar fits the window's height (2026-12-12).** Both strips show as
  many pictures as there's room for, at least the original's four (six at
  1080 lines), and the power bar runs down to the bottom
  (td-assets `sidebar::SidebarView::set_height`). A 640x400 screen is as it
  was, pixel for pixel. `td-headless run --screen --screen-height` draws one.
  - Fixed with it: the strips couldn't be scrolled down with the mouse over
    them, by the arrows or the wheel, since the sidebar was first shown.
- **The Remastered sidebar (2026-12-12),** with `--art remastered` only; the
  classic one is as it was, pixel for pixel (td-assets `hd_sidebar`, `hd_radar`,
  `picture`).
  - The interface's pieces, the build pictures, the list of which is whose and
    the lettering are read from the player's install as the game starts
    (`TEXTURES_SRGB.MEG`, `CONFIG.MEG`); nothing of them is in the repo. If
    they can't be read, it's the classic sidebar. The Remaster's own layout
    files aren't readable, so the places were measured from the pieces and
    may not be the same to the pixel.
  - Three pictures wide, in tabs: structures, infantry, vehicles (with
    aircraft) and support, which is empty until special weapons are ported. A
    tab shows how far its work is, and glows when a building is ready to put
    down and another tab is open.
  - It's as high as the window, in the screen's own pixels. The map has the
    window's whole height beside it, and all of it when the panel is put away.
  - The radar is drawn finer, and starts with the whole map instead of zoomed
    in. A note beside the panel gives a price, the power made and used, or
    what a button does.
  - New units' pictures are our own, at the same size
    (`expansion/ICONS/*_HD.png`). A redraw, once a tick, takes about 4 ms at
    2560x1080 and 11 ms at 4K.
  - Fixed with it, on both sidebars: a click on the Options button opened the
    menu and closed it again at once, as the menu took it for a click beside
    itself.
- **A stopped vehicle shows it (2026-12-12).** Selected, it has a whole box in
  red and white stripes instead of white corners, and with nothing else
  selected the cursor over the ground says it can't move. At night the boxes,
  health bars, pips and placement marks are drawn by a camera of their own
  (td-game `map_camera::MarksCamera`), so the dark no longer dims them. The
  Proving Ground has every building GDI's units need, and two engineers.
- **The repair bay (2026-12-12)** (td-sim `repair_bay`), found missing by
  playing: the building could be built, but nothing could be sent to it.
  - Any vehicle or helicopter of the player's can be sent there, damaged or
    not. A vehicle is repaired 4 points at a time and a helicopter 2, each step
    paid for: from half strength, about a fifth of the price. Out of money, it
    waits for more. Power makes no difference.
  - One at a time. While the bay is busy, a click on it selects it, as in the
    original; vehicles sent together take turns, but a helicopter that finds it
    taken lands beside it and stays there. A whole vehicle stays on the bay
    until it's ordered off or the next one wants it; a helicopter makes way
    for nobody.
  - Soldiers can't use it, nor a drone, nor a vehicle stopped for good. A
    helipad only rearms, as in the original.
  - Selling the bay sells what stands on it first (a click on either, in the
    Sell mode). The 1995 game has its own cursor for that; here it's the
    ordinary one.
  - The computer sends only its badly damaged helicopters. Its vehicles never
    go, as in the original.
  - Five test maps match the real game for 4,000 ticks, sounds and speech
    included.
  - A helipad there from a mission's start is put into its cells over the
    helicopter it brings, which then isn't in its cell's list until it has
    flown once, and couldn't be clicked. EA's code has the same order (the
    Remaster's own client does its picking). Only the click was changed
    (td-sim `click::close_object`); the lists are the original's.
- **The Remaster's music (2026-12-12),** opt-in (`--music remastered|all`, or
  Music in the Extras; td-assets `jukebox`, td-formats `ms_adpcm`). Read from
  `MUSIC.MEG` in the player's install as it plays; none of it is in the
  repository.
  - 113 pieces, seven hours: 54 of this game's (39 remastered, 15 bonus) and
    59 of Red Alert's (44 and 15). Left out: the classic recordings, which the
    game data has, and the short ones for maps and scores.
  - In random order, each once before any comes again. The Repeat setting
    still holds one; Shuffle shows as on. The score screen and the map of the
    world keep their own 1995 pieces.
  - The titles are from the Remaster's table of text. Decoded a block at a
    time as it plays; two whole pieces are the same as ffmpeg's decoding.
  - Played at 0.7 (remastered) and 0.55 (bonus) of full, which makes them on
    average as loud as the 1995 music.
  - The mixer now makes 44,100 samples a second, not 22,050, and fills in
    between a track's samples in a straight line, as it did for sounds.
- **Three kinds of drone (2026-12-12),** for the drone team, which flies one
  at a time (td-sim `drone::DroneKind`). Each has a key, then a click; the one
  that's up comes home first.

  | | Recon (`F`) | Attack (`R`) | Bomber (`G`) |
  |---|---|---|---|
  | Speed | 25 | 21 | 16 |
  | Reach, cells | 14 | 12 | 9 |
  | Sees, cells | 5 | 4 | 3 |
  | Battery | 75 s | 45 s | 45 s |
  | Next one | 10 s | 30 s | 25 s |
  | Next one, if shot down | 60 s | 30 s | 60 s |

  - The attack drone is for tanks: 150 before armour to what it flies into, and
    nothing to who's beside it; with Long Guns it's likely to stop what it
    doesn't destroy. A healthy soldier is left with a quarter of his strength.
    Sent to open ground, it waits for the first vehicle within three cells. It
    doesn't come back, but for Stop, walking or another kind's turn.
  - The bomber drops four grenades into one cell, then comes home.
  - Flown by hand, the armed ones use what they carry only on an enemy clicked
    on. In command logs they're `strike CELL` and `bomb CELL`.
  - Small arms hit a drone 15 times in 100 from within two cells, 10 within
    four, 5 from further. At first they never missed, and with Long Guns no
    drone got to where it was sent.
  - All three are drawn with the one picture, at three sizes, for now.
  - A drone shows nothing of its battery until it's low. Then there are two
    beeps (`DRONELOW1.WAV`, made by `tools/drone_sound.py`) and a faint red
    ring round it, as much of the ring as there's charge left. A selected one
    has its battery in pips instead, blinking when it's low (a bomber's are its
    grenades). A battery always over each was tried, and was distracting; so
    was a blue ring round a selected one, which didn't go with its box.
  - Over a team is a small drone while theirs is up, then a bar until the next
    is ready; with nothing over them, they have one ready. Before, one sent
    back with each fresh battery seemed never to run out.
  - Switching kinds takes 15 to 22 seconds with a recon drone out at 4 to 14
    cells: it comes home, then the 10 seconds for a battery. That's kept: a
    team that looks out all the time can't answer quickly.
  - Low is when it has to turn back, or an attack drone's last 10 seconds.
- **Rocket soldiers look all round (2026-12-12),** with Long Guns (td-sim
  `rocket`), on both sides. Set up, with nobody about, they swept 45 degrees to
  each side of the way they last walked, and saw nothing behind them.
  - Now each looks slowly all round, once in 20 seconds. Those within four
    cells share the circle: three are a third of the way round from each
    other. After seeing an enemy, they watch that way for half a minute.
  - `F` and a click (`watch CELL` in a command log) has the selected ones watch
    one way, 45 degrees to each side, from where they are or are going. A click
    on one, or Stop, or sending him somewhere, undoes it.
  - The Abrams still sweeps to each side of its hull.
- **Spotter drone (2026-12-12),** with New Units, for either side (td-sim
  `drone`): an answer to rocket soldiers hidden in the dark.
  - The drone team is two soldiers but one to the game: $400, from mission 5,
    strength 50, unarmed, sees 2 cells. One throws the drone, the other flies
    it.
  - `F` aims it, as for flares (with both selected, `F` goes from one to the
    other); `drone CELL` in a command log. It goes up to 14 cells from the
    team and sees 5 cells round it, day or night; at night, as a round patch
    of thermal sight.
  - It can be flown by hand. Sent up by a team selected alone, it becomes the
    selection, and each click flies it; a click on its team brings it home.
  - Its battery lasts 75 seconds. With 15 left beyond the straight way home it
    turns back by itself (its bars blink, its circle is red). Clicks still fly
    it, round an enemy, say; three seconds after the last it goes straight
    home. If the battery runs out first, it falls.
  - A fresh battery takes 10 seconds. Then it goes back where it was sent by
    itself, but after being flown by hand it waits: the straight way may not
    be safe. Walking, or Stop, brings it home. If the team dies, it falls.
  - Soldiers' and vehicles' rockets can't hit it. Rifles and machine guns can,
    and shoot at it when there's nobody else to shoot at; so can SAM sites and
    advanced guard towers. Another takes 60 seconds to make.
  - New units now go at the top of the sidebar's strip; at its end, they took
    scrolling past everything else to find.
  - The computer doesn't build or fly them yet, and they have no sounds of
    their own.
  - Checked: 28 campaign missions play out as before, with the options off, with
    Long Guns, night and suppression, and with New Units and fog.
    All 73 test maps match the DLL through tick 300.
- **Mission kills (2026-12-12),** with Long Guns, on both sides (td-sim
  `stuck`): a rocket, tank shell or artillery hit that a vehicle survives may
  stop it for good. Bullets never do.
  - A hit of 20 or more, after armour, has a chance of twice the share of the
    vehicle's full strength it took. One aimed rocket stops a Humvee nine
    times in ten, an MRAP three in four, an Abrams one in three.
  - It rolls to the middle of its cell and smokes. Its gun, turret, sights and
    flares work on. Passengers get out at once, with 25 to 100% of their
    strength left (also, with Long Guns, out of one that's destroyed).
  - An engineer sent to it (the cursor is the one for boarding) stands beside
    it for six seconds, and it drives again, as damaged as it was. He isn't
    used up. The computer never repairs one.
  - It leaves its team, which would wait for it, and can't be recruited.
    Others drive round it. One without a turret can still turn on the spot.
  - Spared: harvesters and construction vehicles (the computer would be stuck
    for good without them), what's on loan, and one still in a factory's door.
  - Benchmark, Long Guns: rocket soldiers now beat the Abrams at the same cost;
    before, nothing did. Otherwise much the same, with more battles that
    nobody wins (3 in 10 of "Artillery, Nod holds"): what's left on both sides
    can't move.
  - It doesn't save a truck from a volley: the Proving Ground's six western
    rocket soldiers destroy a loaded one within a second of the first hit, as
    before. One alone stops it, and the squad gets out.
  - Checked: with the option off, campaign runs play out as before.
- **Clicks as in 1995 (2026-12-12),** found by playing. td-game took every
  click on something of the player's as "select it", so soldiers couldn't be
  sent aboard a transport with the mouse (nor a harvester to a refinery),
  though the cursor said so. Command logs, which give the order itself, never
  showed it.
  - What a left click does is now td-sim's `World::left_click`, tested with
    clicks on the map: board or dock if that's what the cursor shows, else
    select; attack; or order.
  - With nothing selected, or nothing that can act on it, a click on someone
    else's unit or building shows its box and health bar (DISPLAY.CPP
    Mouse_Left_Release). The original selects it; here the selection stays the
    player's alone and td-game keeps what's looked at (`Game::looked_at`)
    until it's gone or out of sight.
  - A right click empties the selection (Mouse_Right_Press). A right-button
    drag still moves the map.
- **Two armoured trucks (2026-12-12),** MRAPs, with New Units (td-data
  `expansion`): GDI's, from mission 7, with a barracks.
  - 240 strength, armoured as a tank, slower than the Humvee and the APC. On
    wheels, so they run nobody over. Five soldiers get in and out by the back
    door as with the APC (`UnitType::has_back_door`; in the original it goes by
    the APC's name), and they fire flares.
  - `MRAPMG`, $800: a .50 that does twice what the Humvee's gun does. With the
    Humvee's own, riflemen at the same cost beat it every time. Against
    soldiers and light vehicles.
  - `MRAPGL`, $900: a grenade launcher, three at a time, three ticks apart as
    in its sound (td-sim `burst`). 30 damage each and a soldier's grenade's
    scatter and blast, but three times as fast; 4½ cells, 9 with Long Guns.
  - The art has its turret at frames 32 to 63 and its doors after that (the
    APC, without a turret, has its doors at 32). Drawn at 0.95 of the size it
    was made at: at 0.8 it was shorter than the Humvee.
  - Benchmark, the mean of every duel at the same cost, in 1995 rules, Long
    Guns, those at night, and those with suppression: the .50 60, 62, 61, 66;
    the grenade launcher 64, 61, 53, 61 (APC 38, 45, 47, 48). Any tank beats
    both. Rocket soldiers alone lose to them, but with others in front they
    are the answer with Long Guns: both trucks and five riflemen win 86 in 100
    against two buggies and 16 riflemen, and 3 in 100 with three rocket
    soldiers for nine of the riflemen.
  - `missions/PROVING.INI` is a place to try them: a GDI base that can build
    everything, and Nod waiting at the four edges.
  - Checked: a game saved in the middle of a fight, with Long Guns, goes on
    the same as the one that wasn't. Without them on the map, 16 campaign runs
    play out as before, 8 more with Long Guns too, and 72 of 73 test maps
    match the DLL for 1,000 ticks.
- **Benchmark battles (2026-12-11):** `td-headless bench` (`bench`): every
  unit against every other at the same cost, eight standard mixed battles
  (both attacking, and either holding), and each unit against its like. About
  18,000 battles in ten seconds on twelve cores.
  - Both sides are the computer's, the player a bystander. In a campaign the
    computer goes only for what the player has or has discovered, so the
    benchmark marks everything discovered; without that the two sides ignore
    each other. At night only the player's side and the rest have a sight of
    their own, so there GDI is the player's.
  - Each layout is fought with the sides of the map and the order in the map's
    lists swapped. It matters: of two equal forces of riflemen the one listed
    first wins 5 in 100, and Nod bikes do better from the west (not looked
    into).
  - It measures head-on fights on open ground, all sent to hunt: not speed,
    scouting, sieges, or what stealth is for.
  - The Abrams: nothing beats it at its price, in any setting (the original's
    medium tank is next). Against tanks it would be even at about $1,300.
    Against soldiers no price up to $2,400 makes it lose.
  - `--price ABRAMS=1600` tries out a price; `--csv` saves every figure.
- **A crash (2026-12-11),** found by the benchmark: a vehicle blows up and
  kills whoever shot it, while others in the same blast have yet to react to
  him. In the original a freed object can still be read; here units, soldiers
  and buildings were gone at once (`Heap::retire` now, as for aircraft). Nine
  such fights match the DLL to 200 ticks past where it stopped; one is kept as
  `BACKFIRE.INI`.
  - Not looked into: among those fights, one with five GDI `ARTY` three to five
    cells from five flamethrowers parts at tick 3. Ours fires one shell more.
- **Videos (2026-12-11):** `--video` (td-game `video`) drives the game's
  clock itself, a sixtieth of a second for each picture, so a slow computer
  makes the same film.
- **Jams at a ford (2026-12-11),** found by giving random orders on
  `FORDS.INI` in both games. Twelve such logs now have the same objects for
  7,000 ticks; one is kept as `FORDS.CMD`.
  - A computer's vehicle, or any harvester, about to turn into a cell where
    a friend stands asks it to move while still driving up (DRIVE.CPP
    While_Moving, MOVE_TEMP). Here it asked only once stopped.
  - A soldier or vehicle the player gives orders leaves its team (EVENT.CPP
    MEGAMISSION). Here reinforcements sent elsewhere could turn back to
    where their team was going.
  - To a soldier, a friend's vehicle still rolling into its last cell is
    moving, not parked (INFANTRY.CPP Can_Enter_Cell, IsDriving).
  - A harvester clicked onto a refinery of the player's goes home to it
    (UNIT.CPP What_Action, RADIO_CAN_LOAD).
  - The original's own: with parked friends on one ford, units take the
    long way round by the other.
  - Left: in three of the logs the count of sound-only random numbers is
    one behind after a soldier is ordered off. No object differs.
- **Missions start at their home waypoint (2026-12-11):** td-game started
  each one looking at the middle of the map. The original puts its view's
  top-left corner at waypoint 26 (DISPLAY.CPP Read_INI), kept on the map;
  td-game's window has the same middle as that 20×16-cell view.
- **Smoking tanks that blow up (2026-12-11),** found by a tank battle made
  in the editor (`TANKFIGHT.INI`, now a test map; the same as the real game for
  3,000 ticks):
  - A unit keeps `IsAnimAttached` while it is being destroyed, after its
    smoke has let go (AnimClass::Detach doesn't clear it). A flame tank's
    blast hits the dying tank too, and must start no new smoke.
  - Smoke or fire that has let go keeps its offset as its coordinate until
    its next turn. Night lighting looked that up as a cell and crashed;
    it and the fog's check now take such a place as not on the map.
- **Brains (2026-12-12):** commanders for the computer (the `td-brains`
  crate). A brain gets a `Report` of what its side knows (td-sim `report`),
  once a second, and gives orders as a player would; it never gets at the
  world. Each is a `Doctrine`, a few numbers. No campaign uses them yet.
  - Attack-move (td-sim `march`) is for them so far: stop for what's in
    reach, fight it, go on. Nothing runs unless it's ordered.
  - `td-headless brains`: every one against every other with the same force,
    both ways round (the two sides of a layout aren't quite the same, and at
    first the one listed first always had the same side, worth up to 5
    points); then the standard forces, every brain on either side. The margin
    is by layout, as battles on one layout go alike.
  - `td-game --battle NAME --brains A,B` shows battle `--battle-number N`.
    Checked: 4 battles, by day and at night, end with the same winner and in
    the same second as the league's. `World::is_watched` shows both sides, and
    changes nothing for them.
- **Side armour (2026-12-12):** `--side-armour`, the Extras dialog, or a
  map's `Rules=side-armour` (td-sim `armour`), on both sides. AP warheads do
  150% to steel vehicles from the side and 200% from behind, a third of the
  circle each; the choice of targets counts it. A standing tank with a turret
  turns its hull to its target.
  - Checked against the DLL with every extra off: 3 test maps and SCG05EA, for
    600 ticks.
- **Range by enemy (2026-12-12):** part of `--long-guns` (td-sim `ranging`).
  An attacker picks its distance by whom it's after, instead of always where
  75 in 100 of its shots hit.
  - One side with it and one without, the same force and brain, on layouts it
    wasn't tuned on: it wins 56 to 61 in 100 by day, 52 to 57 at night.
  - The first version won as often, but let riflemen stop just out of reach
    of tanks' tracks: they beat light and medium tanks 100 and 90 to 10. Only
    `bench --duels` showed it, as in the league both sides have the same
    force. Now each unit's mean is within 5 points of before. (A light tank
    against a Mammoth fell from 87 to 56, bikes against light tanks from 32
    to 2.)
- **Attack-move and formation (2026-12-12):** `Q` and `E` (commands `march`
  and `form`; td-sim `march`, `formation`). Nothing runs unless it's ordered.
  - Each of a group has its own place, on ground that can be walked to from
    the goal: tanks, then other armed vehicles, soldiers, and those who fight
    from afar or not at all. Whoever is ahead slows down, then waits.
  - Its pace goes by how fast each really is on that ground: tracks do 45% of
    their listed speed in the open, soldiers all of it.
  - 15 of all sorts sent across campaign maps, at least 15 cells: as many
    arrive as with a plain move, half as strung out (10 cells, not 18), in
    1.3 times the time. At first it was 1.6: those in front stopped in passes.
  - A brain that does only this, "Formation", leads the league under every set
    of rules.
  - Against the same force standing where it is (each on guard, 32 battles of
    each of 16 forces), Formation wins 65 in 100 by the 1995 rules, 56 with
    Long Guns and 54 at night: the best of them all, or within the margin.
    Ten riflemen and two rocket soldiers on guard win 80 to 84 in 100 by day
    against the same, whoever leads. Not waiting for the rest once anyone is
    in contact made no difference.
- **Guard, patrol and rally points (2026-12-12):** `G`, `T`, and `Q` with a
  factory selected (commands `post`, `patrol`, `rally`; td-sim `standing`);
  also keys for scatter (`X`) and stop (`Z`). Nothing runs unless it's ordered.
  - On guard, whoever is within 10 cells of one that's fighting or was shot at
    comes to help, up to 13 cells from its own post, and then goes back.
  - Attackers against the same force on guard, wins in 100 with the plain
    guard and with this one: Formation 65 and 36 by the 1995 rules, 56 and 41
    with Long Guns, 54 and 45 at night. March and Hunt fall further.
  - The brain "Ambush" uses it, and now leads the league by day: 73 to
    Formation's 64 by the 1995 rules, 68 to 64 with Long Guns. At night they
    are level at 61.
- **Flanking that works (2026-12-12):** the brain "Pincer". Half of each kind
  lines up 12 cells in front of the enemy and half 12 cells to its side, each
  half in formation; once both are there, or anyone meets the enemy, both go
  in. "Trap" stands on guard for a minute and a half first.
  - `td-headless brains --dug-in`: each brain attacks the same force on guard.
    Attacks won in 100 (128 of each force; a draw isn't a win), by the 1995
    rules, with Long Guns and side armour, and at night with Long Guns and
    suppression: Pincer 46, 48, 51; Formation 35, 40, 43; March 23, 27, 23.
  - What didn't help: only lining up in front first (36, 36, 40), keeping the
    halves level with each other on the way in, and sending only the fastest
    that pierce armour round, as "Flank" does (about the same as Formation).
  - The league, under the same three sets of rules: Trap 71, 66, 61; Pincer
    66, 59, 61; Ambush 66, 62, 56; Formation 60, 59, 59; nobody else over 53.
    (Each brain added changes everyone's points.)
