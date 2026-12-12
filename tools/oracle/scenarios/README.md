# Test maps for the oracle

Small scenarios written for rustydawn, not taken from the game. Each puts a few
objects on an empty 32x32 temperate map so that one part of the game logic can
be compared with the real game tick for tick, away from everything not yet
ported. `compare.py` runs them along with the campaign maps:

```sh
tools/oracle/compare.py --ticks 3000 tools/oracle/scenarios/*.INI
```

| Map | What it checks |
|-----|----------------|
| `TWOTANKS.INI` | Two tanks on guard: the mission timers, and the `rand()` calls each wake-up makes. |
| `GUARDS.INI` | Guarding tanks with buildings around them: the player's helipad and its Orca, an armed and an unarmed computer building, and the buildings' looping animations. |
| `HELIPAD.INI` | A computer helipad with its helicopter waiting on the pad, and no player units in sight. |
| `ORDERS.INI` | The player's orders, from `ORDERS.CMD`: guard area for a tank and riflemen, guard for a guard tower, stop for Rambo, the tanks and an unarmed civilian, and selections (the first one's voice reply, an enemy that can't be selected, and Rambo's idle speech stopping while he's selected). |
| `INFANTRY.INI` | Soldiers on guard, fidgeting: riflemen and a grenadier on both sides, and the player's Rambo, Moebius and a civilian (whose idle speech draws from `Sim_Random`). |
| `DRIVE.INI` | Vehicles driving, from `DRIVE.CMD`: a medium tank turning round and driving round a line of trees and back (straight, diagonal and corner tracks, and switching onto a corner part way along), a jeep sent back while still moving, a mammoth tank stopped on the way, and an MCV driving north-west. The 90-degree corner track isn't used: paths rarely turn that sharply. |
| `FIGHT.INI` | Two riflemen a side, two cells apart, on guard. The computer's nearer man finds the player's (`Greatest_Threat`'s ring scan) and fires; his further man is just out of range. The bullet hits at once, the victim lies down and shoots back, a near miss sends the computer's other man hunting, soldiers crawl, and two die. The player's men can't see the enemy at first, so don't fire first. |
| `GRENADE.INI` | `FIGHT.INI` with grenadiers. Grenades arc (and miss) and warn the cell they land in, so the computer's men there run; blasts leave craters; a grenadier blows up as he dies, and his blast passes over those the grenade's own blast hasn't reached yet. |
| `BACKFIRE.INI` | Nod's flamethrowers against Humvees: one blows up and kills the soldier who shot it, while others caught in the same blast still turn on him (tick 167). |
| `ROCKET.INI` | `FIGHT.INI` with bazookas: rockets home in, trailing smoke. Everyone is dead by tick 504, when the oracle can no longer list objects, so compare 500 ticks. |
| `FLAME.INI` | `FIGHT.INI` with flamethrowers: flames stuck to the shooter, small fires and smoke ahead of them, scorch marks, the extra 5 damage a hit on a flamethrower does, napalm when one dies, and fire damage. Fires have Remaster stand-in animations, which the oracle lists in their place. |
| `TREES.INI` | `FLAME.INI` with four trees beside the soldiers: trees catch fire, burn (fire stuck to them does damage), and the fire goes out. None burns down, so crumbling isn't checked. |
| `TANKS.INI` | A medium tank and a light tank on guard, four cells apart: turrets, shells from the ends of the barrels (the barrel's reach counts towards range), reloading, smoke once badly hurt, and the light tank blowing up (its crewman's coin toss comes up tails). |
| `CREW.INI` | `TANKS.INI` with a computer jeep in place of the light tank: the jeep is destroyed and its crewman climbs out, scatters, and hunts the tank. |
| `CRUSH.INI` | A computer medium tank beside two of the player's riflemen, a cell apart: it shells them, their rifles provoke it, and it drives over each in turn. The player's power plant, far off, is only there to be seen. |
| `JEEP.INI` | The player's jeep on guard against two computer riflemen: its machine gun, and the riflemen fighting back. |
| `TOWER.INI` | A computer guard tower with no power plant, and two of the player's riflemen, one in its range only. The tower picks one, fires its chain gun, takes rifle fire and turns on whoever hurts it; once a minute, short of power, it loses a point of strength. |
| `TURRET.INI` | A computer turret against two riflemen and a medium tank on different sides: the turret turns to each target, fires, and is destroyed (craters, fires, fireballs, then its rubble). Nobody survives it. |
| `RUBBLE.INI` | Two computer tanks shelling the player's power plant: fires once it is badly hurt, its power falling with its strength, and its destruction, with two riflemen running out of the ruins. |
| `OBELISK.INI` | A computer obelisk and advanced guard tower on an advanced power plant, against two riflemen and a medium tank: the obelisk charges and fires its laser (scorching the ground), the tower fires its missiles. |
| `LOWPOWER.INI` | `OBELISK.INI` on an ordinary power plant, too little for both: the obelisk never charges, and the tower only fires once the tank has destroyed the obelisk. |
| `SCATTER.INI` | From `SCATTER.CMD`: the player's medium tank, jeep, riflemen and grenadier scatter; again while still moving (the vehicles ignore it); and again once stopped. |
| `HARVEST.INI` | A computer harvester beside a field of Tiberium, and a refinery: it looks for Tiberium (the ring search's shuffles), harvests it scoop by scoop, finds the refinery, is guided onto the pad, backs in, and is unloaded bail by bail before driving out to harvest again. The Tiberium grows and spreads (two cells after each 142-tick scan of the map). |
| `REFINERY.INI` | Two computer harvesters and the player's, a refinery each: the second computer harvester waits beside the busy refinery (`Nearby_Location`, and the original's odd cell arithmetic) for its turn; the player's harvester makes two trips, its loads worth far less than the computer's. |
| `WALK.INI` | Soldiers walking, from `WALK.CMD`: a rifleman round a line of trees and back (the pathfinder, spots, the move flash), two sent together to one cell (only the first answers), a grenadier and Rambo sent onto a power plant (no flash; they stop beside it), and a civilian stopped partway (it forgets the rest of its path). |
| `FLY.INI` | Helicopters flying: the player's Orca and two computer aircraft start in the air (each stays listed in its first cell while it flies). The Orca flies home and lands on the player's helipad; the unarmed transport lands where it is; the computer's helicopter, with no helipad of its own, lands by its base and keeps being moved on (no radio contact) to land again nearby. |
| `AIRMOVE.INI` | From `AIRMOVE.CMD`: the player's Orca takes off from its helipad and lands where sent, the transport flies between the buildings, and the Orca is sent back beside the pad. The soldier beside the pad reveals it, which brings its free Orca. |
| `AIRORDER.INI` | From `AIRORDER.CMD`: the player's helicopters. Both helipads get their free Orcas when seen; a third Orca is bought, and with the pads taken flies in from the west edge to land beside them. One Orca attacks a computer power plant and flies home to rearm; another attacks a harvester, and finds its pad taken by the bought Orca, sent there meanwhile, so it lands beside it; rearmed, the first attacks again. |
| `AIRATTACK.INI` | Two computer helicopters and the free one from their helipad attack the player's tanks, jeep and riflemen (who can't hit back): they pick a spot within range, fly there, fire in pairs, run out, fly home one at a time to rearm on the pad, and come back. |
| `SAMSITE.INI` | `AIRATTACK.INI` with two of the player's SAM sites: they rise, turn, fire two missiles each and sink again, and shoot down all three helicopters (one of which started in the air, so its wreck stays in its first cell's list). |
| `PLANE.INI` | Two computer A10s hunting the player's units and buildings: each turns on its target, drops its napalm in three runs (reloading between them), and leaves off the north edge; the player's SAM site fires at them and misses. |
| `HUNT.INI` | A computer light tank hunting: of a SAM site 28 cells off and a medium tank 14 off, it goes for the tank. A target's worth is its reward plus its risk, and the game works the risk out from the main weapon (damage, reach and rate of fire: 120 for the SAM site's missiles, 45 for the tank's gun) rather than taking the type tables' figures (300 and 80), which would pick the SAM site. |
| `HUNT2.INI` | The same hunter with a rifleman 10 cells off and a medium tank 13 off: it goes for the tank, so a map-wide scan divides a target's worth by its distance in cells (squaring the distance would pick the rifleman). |
| `TRIGTIME.INI` | Time triggers: a flare at the drop zone (waypoint 25) after two tenths of a minute, a persistent one every three, a credits trigger at once, and a win after ten. The houses count time in 90-tick steps from their first turn, and the game ends (the oracle's advance returns false) the second after the win. |
| `TRIGKILL.INI` | A rifleman whose "destroyed" trigger sends every computer unit hunting; the computer's light tank, far off, comes in, and its "attacked" trigger and the computer's "# units destroyed" put up flares. Once the computer has nothing left, past the first 30 seconds, its "all destroyed" trigger wins the game for the player. |
| `TRIGCELL.INI` | From `TRIGCELL.CMD`: the player's jeep drives over a cell trigger (once) and a persistent one on two cells (each time), then finds a computer tank, whose "discovered" trigger and its house's "house discovered" trigger put up flares. |
| `TRIGWIN.INI` | A win held back by two "allow win" triggers. Destroying one of them (`Dstry Trig 'XXXX'`) deletes it twice in the original, so the house's count of blockers drops by two and the win goes ahead four seconds later. |
| `TRIGLOSE.INI` | Two computer light tanks hunt the player's communications centre. Hits spring the player's "attacked" house trigger (at most every 70 seconds); the player having no factory springs "no factories"; the centre's destruction springs its "destroyed = lose" trigger, and the player loses. |
| `TEAMMOVE.INI` | Two computer team types, made every 90 ticks up to their limit of one each (no autocreate). The first recruits two of the three riflemen and the light tank, gathers them, then moves between waypoints, guards for a tenth of a minute, and loops back; the lower-priority second gets the last rifleman, walks to a waypoint and guards. Its "Dstry Teams" trigger deletes it, and the house makes it again. The player's tank, far off, sees nothing. |
| `TEAMATK.INI` | A computer round-about team of two light tanks and two riflemen attacking the player's units: it recruits, sets out, picks its targets with `Greatest_Threat`, and the members find their way round the regions their house's threat map rates above the team's risk. Three of the four die; reinforcable, the team is then under strength and falls back towards the house's hand of Nod (`Safety_Point`). |
| `REINF.INI` | Ground reinforcements from the map's edges (`Reinforce.`, `Do_Reinforcements`): the computer's light tank and three riflemen from the east, the player's jeep and two grenadiers from the north, each forced into a team that moves to a waypoint (the computer's then guards). |
| `BOARD.INI` | From `BOARD.CMD`: three of the player's riflemen board an APC (it turns its door to them and opens it, each is sent beside it, then called in), and a rifleman and a grenadier board a landed transport helicopter; the APC drives off and lets them out, and the helicopter flies off, lands and lets them out where it stands (no reinforcement waypoint). |
| `APC.INI` | APCs carrying riflemen in as reinforcements. The player's drives to a waypoint and unloads (`Mission_Unload`: turn, open the door, one out at a time, close it); the computer's guards on the way in, and the player's tank destroys it, so its passengers get out and scatter. |
| `A10.INI` | Two A10s, the computer's reinforcements with no team: lent, they hunt, all going for the first one's target, and leave once out of bombs. |
| `TRAN.INI` | Transport helicopters with no team, from the computer (east) and the player (north): each flies to the reinforcement waypoint (27), lands, lets its soldiers out one at a time (each held until clear of it), and, lent, flies home off the map. |
| `TRANTEAM.INI` | Transport helicopters in teams: each side's moves to a waypoint (a clear landing zone near it), unloads for the team and leaves; the soldiers guard. A third, empty and alone, flies to a waypoint by the player's tank and lands. |
| `HOVER.INI` | Hovercraft bringing reinforcements from the south onto a beach: the player's (two riflemen and a jeep, no team) lands, puts everyone down at once and stalls there with the jeep in front of it, as in the real game; the computer's (two grenadiers in a team) lands beside it, unloads and goes back off the map, and the team guards. Uses `HOVER.BIN`. |
| `SHIP.INI` | Gunboats brought in by sea: one alone, lent, sails in from the east edge along the top row of water and on across the map; another, in a team, comes in the same way and heads for a waypoint on the water. Uses `SHIP.BIN`. |
| `HAND.INI` | The computer's hand of Nod, started by a "Production" trigger, builds the riflemen its prebuilt team type wants, one at a time, until its 500 credits run out; they walk out to its exit cells. The team type's grenadiers are GDI-only, so aren't built. |
| `PYLE.INI` | The same for the computer's barracks (GDI, with the player as Nod): a random mix of riflemen and grenadiers, walking out to the right of a sandbag that blocks the first exit cell. |
| `WEAP.INI` | The computer's weapons factory builds a team type's jeeps and medium tank in turn: each starts inside, the door opens, it drives out on its track and the door closes behind it. |
| `BASE.INI` | The computer's construction yard puts back what is missing from its `[Base]` plan: a refinery (which brings a free harvester once up) and then a hand of Nod, each playing its going-up animation. A rifleman of its own stands on each site and is told to move off first, which holds each building back. |
| `AFLD.INI` | The computer's airstrip, started by a "Production" trigger, buys light tanks until its money runs out; each is flown in by a cargo plane from the east edge level with the runway, which comes down over it, drops the tank at the airstrip's exit and flies back off the map. |
| `TIBWALK.INI` | Three riflemen and a chem warrior, brought in from the north, walk across a band of Tiberium: each step that ends on it costs a rifleman 2 points; the chem warrior is unhurt. |
| `REPAIR.INI` | The computer repairs its badly damaged buildings (a quarter strength or less, in early missions) while it has 1,000 credits: 5 points every 15 frames, each step paid for, until whole or out of money. A silo above the threshold is left alone; the turret repairs while trading shots with the player's HQ and its survivor. |
| `BAY.INI` | Vehicles on the player's two repair bays, from `BAY.CMD`: a medium tank is repaired 4 points at a time and ordered off half done; a jeep and a personnel carrier sent together take turns, the jeep making way once whole; with the money gone, repairs wait until a power plant is sold; a light tank that needs nothing just stands there; a harvester is sold on its bay, then the bay; the other bay is sold with a vehicle on it, and again with a tank driving onto it. |
| `BAYAIR.INI` | Helicopters on the player's repair bays, from `BAYAIR.CMD`: an Orca and a transport are repaired 2 points at a time; a tank sent to the busy bay only selects it; the Orca is ordered off before it's whole, then sent back along with the tank, which gets there first (the Orca lands beside the bay); the transport is sold on its bay, and the Orca goes there instead. |
| `BAYCOMP.INI` | The computer's badly damaged Apache goes to its repair bay by itself, is repaired, and is sent off again. |
| `BAYLOST.INI` | A tank on the player's damaged repair bay (from `BAYLOST.CMD`), shot at by two light tanks while it is repaired, until the bay is destroyed under it. |
| `BAYSELL.INI` | With no money, the player's jeep is sold on the repair bay, and what it fetched repairs a mammoth tank until it runs out (from `BAYSELL.CMD`). |
| `DEFEND.INI` | The player's riflemen shoot a computer harvester harvesting beside them: it calls for help, and the computer's grenadier, buggy, tank and one rifleman come (the sticky rifleman stays), while the harvester drives at the riflemen and runs them down. |
| `BLOSSOM.INI` | 49 blossom trees with the player's riflemen among them: each turn each tree has a 1 in 5,000 chance (`rand()`) to grow its pod; grown, it starts puffing spores on a 1 in 256 chance from the Westwood library's own generator (`Random()`), hurting the riflemen beside it. |
| `STEALTH.INI` | Stealth tanks cloaking: the computer's fade out, drive off once hidden and fade back in to fire; a badly damaged one keeps giving up halfway. From `STEALTH.CMD`: the player's tank, cloaked in the only way out of a walled pen, shimmers each time the computer's harvester bumps into it, then drives back and forth past a computer grenadier, shimmering beside it, and again when its grenades land after it has vanished. |
| `DEPLOY.INI` | MCVs unfolding, from `DEPLOY.CMD`: each clicked on when it alone is selected. One turns from north to south-west first; one already faces south-west; one at half strength makes a half-strength construction yard; one has sandbags where the yard's corner would go and stays an MCV; one clicked while starting to drive stops and stays an MCV. |
| `ATTACK.INI` | Attack orders by clicking, from `ATTACK.CMD` (each object clicked where it is drawn): a guard tower alone pointed at a rifleman, a tank at the hand of Nod, an unarmed MCV at a rifleman (it drives at him to crush him), two riflemen at another, a jeep and the guard tower together at a light tank (the jeep attacks; the tower, out of range, does nothing), and the tank clicking a friendly jeep and itself (nothing happens). |
| `FORCE.INI` | Force fire, Ctrl and a click, from `FORCE.CMD` (the driver holds Ctrl through `INPUT_REQUEST_SPECIAL_KEYS`): a tank at open ground beside it, a rifleman at tiberium (he walks there: the original won't fire at a cell with an overlay other than a wall), a rifleman and a grenadier at their own side's jeep (they shoot it up), the tank at sandbags and then a brick wall, and the jeep at ground out of range (it drives closer). |
| `BLOCKED.INI` | Vehicles blocked by an enemy, from `BLOCKED.CMD`: two jeeps sent two cells north through the only gaps in a row of sandbags, where a rifleman and a buggy stand. Close to its destination a player's path may run through an enemy; when the jeep reaches it, it puts the move aside (`Override_Mission`) and attacks what's in its way. |
| `PRODUCE.INI` | The player's production, from `PRODUCE.CMD`, with soldiers in sight of a construction yard, barracks, refinery and weapons factory: the sidebar filling (an announcement each), a rifleman, a jeep and a power plant built at once, the jeep held and resumed, a grenadier refused while the rifleman is under way, the rifleman and jeep leaving their factories, the power plant refused far from the base and set down beside it (the yard acting busy while it goes up), and a grenadier and a held jeep cancelled and refunded. |
| `CAPTURE.INI` | Engineers capturing, from `CAPTURE.CMD`: the player's two engineers, each sent by a click into a computer building beside it, walk in and take a power plant and a hand of Nod (power, concrete and the barracks' factory change hands; "Nod building captured", then "new construction options" for the hand of Nod). |
| `CAPHUNT.INI` | A computer engineer hunting: it picks one of the player's buildings to capture (`Greatest_Threat` with `THREAT_CAPTURE`), walks in and takes it ("GDI building captured"). |
| `CAPPAD.INI` | From `CAPPAD.CMD`: the player's engineer, beside a computer helipad with its helicopter on it, is sent into the pad (by clicking the pad's other cell, clear of the helicopter). It walks past the helicopter and takes the pad. The helicopter isn't captured with it, and is told to leave. |
| `FORDS.INI` | The mission `missions/NIGHTWATCH.INI` by day, with medium tanks in place of its Abrams (an editor script made both): a river with two fords, patrols, attacks over both, reinforcements for both sides, and teams broken up when Nod's base is hit. `FORDS.CMD` crowds the fords with random orders, some to reinforcements still on their way. |
| `HARVHOME.INI` | `REFINERY.INI`'s map. From `HARVHOME.CMD`: the player's harvester clicked onto its refinery part way through a load, and again later, then told to move off on the way. |
| `EDITOR.INI` | A map made whole by the map editor, from `tools/clips/EDITOR-BASES.TXT` (`td-headless map edit EDITOR.INI --script ...`; its `.BIN`, all clear ground, is left out): two bases with walls, Tiberium and harvesters, a village between them, and Nod's hunters attacking. |
| `TANKFIGHT.INI` | A tank battle from the map editor, from `tools/clips/EDITOR-TANKS.TXT` (its `.BIN`, a road and some rough ground, is left out): 21 vehicles, nearly all hunting. Flame tanks blow up while smoking, and their blast, which hits them too, must start no new smoke. |

A map can have a command log beside it with the same name ending `.CMD`
(the format is in `td_sim::command`); `compare.py` plays it in both engines.

They are plain scenario INI files with CRLF line endings, like the game's own.
There is no `[TEMPLATE]` section, and no BIN file except `HOVER.BIN` and
`SHIP.BIN`, so every cell is clear ground. Those two are written by a short
script rather than in an editor: two bytes a cell (template, icon) for the
whole 64x64 grid, water (`W1`, bytes 1, 0) on some rows and clear ground
(0xFF, 0) on the rest. `HOVER.BIN` has water on rows 44 and down (the map's
bottom four rows), which gives the hovercraft its beach; `SHIP.BIN` has it on
rows 19 and up (the top four), the gunboats' shipping lane. Neither INI
parser takes comments, so notes about a map go here rather than in the file.

Keep each map to what is ported. Anything that isn't will make the two engines
part, often far from where the map's subject is. Things to keep out so far:

- **Aircraft, and SAM sites.** Aircraft don't fly or fight yet, so a SAM site
  has nothing to do. The computer's armed helicopter finds the player's units
  across the whole map, so it gets a map of its own.
- **The computer selling a building under attack.** It may sell off a
  damaged building (from the third mission on), which isn't ported. Its
  defenders and repairs are (`DEFEND.INI`, `REPAIR.INI`).
- **Civilians from a destroyed building.** An unarmed building sometimes
  leaves a civilian, who may be a technician; which buildings make
  technicians isn't known yet.
- **One turn removing two objects ahead of it in the logic.** The real game
  steps back through its object list by one for each object removed during a
  turn, as if each had come earlier; when the first object (a tank crushing
  two soldiers at once, say) removes two, it reads before the start of the
  list and crashes. Ours can't follow it there.
- **Grenadiers and flamethrowers in one fight.** With two of each a side,
  the computer's hunters part from the real game at tick 38: after the
  player's men die, the real game makes no `rand()` call where ours breaks
  a tie between the bodies. Not understood yet; each weapon on its own
  matches.
- **Special weapons, and the player's production.** The Airstrike,
  Nuclear Missile and Ion Cannon trigger actions aren't ported, nor is the
  player's production (the sidebar). Air reinforcements need waypoint 27,
  the hovercraft needs water at the bottom of the map with land above it,
  and the gunboat a row of water right across it.
- **The build level.** A test map is a custom map to the real game: its
  build level is `[Basic] BuildLevel`, or 98 without one, not its
  scenario number. It decides, among other things, whether a computer
  harvester runs down soldiers shooting at it (above 8) and how many teams
  an alerted computer sends.
- **The player's teams.** They never recruit, so a team type for the
  player only does anything as reinforcements.
- **Teams with team types.** Give any map with team types a
  `[Triggers]` section, even a trigger that never fires: without one the
  real game crashes as the scenario starts.
- **Computer civilians.** They wander off at random (`Scatter`), which isn't
  ported. The player's own civilians are fine.
- **Anything in a vehicle's way.** A vehicle blocked by a friend asks it to
  move, which isn't ported. Keep vehicles' routes clear of each other.
- **A player with nothing in view.** The oracle's object query fails when the
  player can see no object.
