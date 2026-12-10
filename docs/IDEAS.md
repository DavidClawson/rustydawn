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
  separate game mode.

## Gameplay enhancements

Already listed under Phase 7 in `PLAN.md`: rally points, waypoint queues,
patrols, better pathfinding, AI fixes.
