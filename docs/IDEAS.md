# rustydawn: ideas for someday

A parking lot, not a plan. Ideas land here so they aren't lost; nothing here
is promised or scheduled. When one is taken up it moves to `PLAN.md`. Every
one is an opt-in layer over the faithful game (see "Fidelity model" in
`PLAN.md`): the 1995 game stays the default and stays checkable.

## Why these stay cheap to keep open

- The simulation knows nothing about pixels: positions are leptons, facings
  are 0-255 directions, and animation state is plain numbers. Anything that
  draws can read it.
- Drawing is already split: `td_sim::sprites` says what each object shows
  (from the original's `Draw_It` rules), and a painter supplies the pixels.
  The classic painter is a palette compositor; others can sit beside it.
- A renderer that wants more than frame numbers (a 3D one, say) can read
  the objects' state directly: facing, turret facing, altitude, firing,
  door and animation stages.

## Presentation

- **Remastered HD art** as an alternative painter over the same sprite
  list. (Recorded 2026-12-09.)
- **Large screens:** a resizable window, zoom, and a bigger view. More view
  means more sight, so keep a "classic viewport" option.
- **Using more of Bevy:** camera moves (smooth pan, zoom, a little screen
  shake for explosions), shaders (water, Tiberium glow, a soft-edged shroud,
  colour grading), and light sources (muzzle flashes and explosions lighting
  the ground, a day/night tint).
- **3D models**, e.g. made in Blender, for vehicles, soldiers and buildings,
  posed from the sim's facings and animation states, over the same 2D map
  or a 3D terrain. Likely a big project, and only worth it for fun.
- **Night missions** (David's idea, 2026-12-10): darkness, with lights
  from buildings, vehicles, muzzle flashes and fires; night-vision gear
  that turns the view green and limits its range; thermal views where
  tanks and soldiers glow red against cold terrain. The looks are
  presentation, but shorter sight at night changes the game, so that part
  would be a gameplay feature with its own toggle (and new missions or
  mission variants to use it).
- **New animations and effects:** smoother turning and walking (drawn
  between ticks), richer explosions, debris.

## Scale

- **Bigger maps with more units.** The original's limits (64×64 cells, its
  object counts) are baked into the faithful game; lifting them would be a
  separate game mode. Around 10× the area was suggested (e.g. 200×200
  cells; 2026-12-11). The 64-cell width is built into the original's cell
  numbers (`y * 64 + x`, `& 0x3F`), and into td-sim in about 70 places,
  so this needs a map size that isn't fixed, with the 64×64 maps kept
  exactly as they are for the oracle. A map editor should take the map
  size as a setting from the start, even while the game supports only
  64×64.

## Maps and missions (2026-12-11)

- **A map editor:** taken up 2026-12-11, see `PLAN.md`.
- **Add-on missions**, then an add-on campaign. Briefings would be text;
  new voice lines and movies aren't possible.
- **A night raid across a large area with several bases:** sneak in some
  way; once the alarm is raised, a few roads or other ways out. That needs
  an "alarm" state (bases that are alerted and those that aren't yet),
  which could build on night rules, fog of war and the triggers.

## Seeing at night (2026-12-11)

These add to the night rules, which have flares (the Humvee and the buggy)
and goggles for everyone or no one.

- **Tank searchlights:** a beam that follows the turret. The tank sees
  further where it points, and gives itself away to everyone.
- **Star shells:** artillery sends up a flare much further off than a
  Humvee can, to light a base before a raid.
- **Sights that differ by unit ("multispectral"),** so that who you bring
  matters at night:
  - **Night vision** makes the most of what light there is: the unit sees
    the ground and everything on it, further than the naked eye. The
    ground it sees that way could be tinted green, only there rather than
    over the whole screen.
  - **Thermal** sees heat and nothing else: vehicles, soldiers and fires
    out to about daylight range, but not the ground, nor what's cold (a
    building without power, say). The ground stays dark, and the enemy
    shows on it as a red shape, glowing or outlined.
  - How it might fit: fog of war already shows single things on ground
    that's out of sight (`World::glimpsed`, for enemies who have just
    fired), and what thermal sights pick up could be shown the same way,
    with its own look. One thing to change: such things are fired at
    inaccurately now, and a thermal sight should allow an aimed shot, at
    least by the unit that has it.
  - Red and green are hard for some people to tell apart, so the two
    should differ in more than colour (a solid glow and an outline).
  - Open: which units have which; whether smoke, trees or a cloaked
    stealth tank hide from thermal; whether the computer is held to the
    dark too (it sees everything now).

## Terrain (2026-12-11)

- **Speeds for grass, dirt, dirt roads and paved roads.** The original
  already has a speed for each kind of ground and each kind of movement
  (CONST.CPP `Ground`): soldiers are faster on roads than on open ground,
  tracked vehicles a little faster, and wheeled vehicles the same on both.
  It has only one kind of road, though, and its pathfinding counts every
  open cell the same (FINDPATH.CPP `Passable_Cell`), so units never go
  out of their way to use a road. Ideas: more kinds of ground, and paths
  (and patrols) that weigh the time a cell takes, so convoys stick to
  roads.
- **Height ("2.5D"):** ridges and hills that hide units behind them,
  give vantage points (seeing and firing further), and block line of
  sight. The original has no height at all; cliffs are only impassable
  cells. This needs a height for each cell in the map format, line of
  sight in the sight and fog code, and art that shows height.
- **Buildings as cover**, from the map (houses, walls) or placed.

## New units and assets (2026-12-11)

New art has to be original: the game's art is EA's and only read from the
player's install, and nothing made from it can be given out. Art made with
the help of AI is fine (it wasn't at first; changed 2026-12-11), as long as
it's none of EA's and fits with what's there. The first is the Abrams, taken
up 2026-12-11 (see `PLAN.md` and [`expansion/`](../expansion/README.md));
then two MRAPs that carry troops, one with a machine gun and one with a
grenade launcher (2026-12-12). Until there is art, stand-ins will do: an existing unit with a chevron or a coloured line
over it, or a building with a label ("DRONE" on a weapons factory).

- **A sniper team:** a spotter and a sniper who work together. Camouflage
  that's like stealth but not perfect (seen close up or when firing, for
  instance); a silenced rifle that doesn't give the shooter away; the
  spotter sees far and has a thermal sight (seeing through night and
  camouflage).
- **Drones:** a two- or three-soldier drone team that launches spotter
  drones and is vulnerable itself; one-way attack drones; a drone factory
  in the base that launches drones to scout. The team and its spotter drone
  are in, with New Units, and so are its attack drone and its bomber
  (2026-12-12); the factory isn't.
- **Artillery that sets up ("siege mode")**: the MLRS or Nod's artillery
  emplaces, taking 20 to 30 seconds to calibrate, then fires much further,
  even into ground it can't see, but inaccurately. More accurate when
  your units can see the target, or with a trained observer correcting
  the fire so that later shots land closer. The MLRS fires a barrage
  (say 8 rounds), then takes a long time to reload, and perhaps it's
  most accurate on its first shot. Counter-battery: long-range artillery
  can be traced back to where it fired from.

## Gameplay enhancements

Already listed under Phase 7 in `PLAN.md`: rally points, waypoint queues,
patrols, better pathfinding, AI fixes.

## Multiplayer (2026-12-12, after the first release)

- Players' computers all run the same game and exchange only orders, as in
  1995. A small server passes the orders on, needs no game files, and could run
  on a player's computer, a Raspberry Pi or a cloud machine.
- The larger part is in the simulation, which has one human player: a
  selection, sidebar and view for each, and the multiplayer rules. First two
  windows on one computer, then a home network, then the internet.

## Orders and brains (2026-12-12)

- **Orders,** each an extra: attack-move (go there, and fight what's met on the
  way), guard that looks for enemies and calls on friends close by, patrol,
  rally points for factories, and veterancy. The simulation has the original's
  area guard, but td-game has no key for it. `A` pans the map now, `P` pauses
  and `G` is the bomber drone, so the keys need a plan.
- **What the player's units do by themselves:** what a sensible soldier would,
  and never overrule an order: pick targets, shoot back, warn friends. No
  leaving a post, spending money or using up a drone unasked.
- **Brains for the computer** that can be swapped: what it knows (only what its
  side has seen), what it wants, and the orders it gives, the same as a
  player's. So two brains can play each other, and one could take a
  player's place in multiplayer.
  - Rules written by hand first: tanks don't go into the dark without soldiers
    or a drone; pin, then flank; pull back what's badly hurt.
  - A tournament to judge them, from the benchmark battles: over many maps,
    sides swapped, some kept back for the final test.
  - Then learning: tuning the rules' numbers by playing thousands of games,
    before anything like a neural network.
- The original's computer stays the default.
- **Started** (2026-12-12): `crates/td-brains`, `td-headless brains` and
  `td-game --battle` (see `PLAN.md`). Points in a hundred on open ground, 32
  battles of each, both sides with the same force, give or take 1 to 2:
  - 1995 rules: staying together is best (57); the original computer's order,
    everyone hunting alone, is far behind (36).
  - Long Guns by day: all within 47 to 53.
  - Long Guns, night and suppression: letting them come (58) and drawing back
    the badly hurt (56) beat going forward (42 to 48). Hunt's 58 isn't fair:
    the computer's hunters know where the enemy is.
  - Going round the side loses a little everywhere, with side armour too (47):
    tanks keep turning to whoever they fight, and only 12 in 100 hits on them
    come from the side or behind (6 without flankers). Arriving at the same
    moment as the attack in front is the next thing to try.
  - An Abrams beats everything at its price, whoever commands.
- **How near to fight.** On an attack-move, closing in until 75 in 100 shots
  hit is no better than stopping at first reach (Hunt gains 3 to 5 points on
  the rest): the first shots, from a standstill, are worth more than better
  aim. But it's one rule for everyone. Better: each works out where it does
  well against this enemy: a rifleman close to a rocket soldier who's loading,
  a tank out of a rifle's reach.
- **Moving in formation:** a group ordered to go keeps together, at the pace
  of the slowest, tanks in front or wherever they're told. The brains'
  "Together" does it already, by short bounds; a player's order could too.
- **Realistic tank gunnery,** tried by changing one number in Long Guns: with
  85 hits in a hundred at full reach instead of 35, battles of armour get
  longer, not shorter (78 to 127 seconds), as tanks stop further out, where a
  hit does less. Rocket soldiers then beat the Abrams at its price.
