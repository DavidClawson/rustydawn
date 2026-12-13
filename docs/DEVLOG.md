# rustydawn dev log

Notes and screenshots as the port grows, newest first. The detailed record
of what was ported and how it was checked is in [`PLAN.md`](PLAN.md).

> **About the screenshots.** They show the original game's art and text,
> and the Remastered Collection's art, which belong to Electronic Arts,
> drawn by rustydawn from a copy of the game the player owns. They're here only to show the project's progress.
> rustydawn is an unofficial fan project, not affiliated with, endorsed by,
> or sponsored by Electronic Arts. "Command & Conquer" and "Tiberian Dawn"
> are trademarks of Electronic Arts Inc. The repository contains no game
> files.

## 2026-12-12: Brains, and going in formation

![The same attack twice, one above the other. Above, the Humvees and the troop carrier race ahead of the tanks and are shot up before the rest arrive. Below, tanks, Humvees and carrier drive up in one line with the soldiers behind, and lose one Humvee](devlog/2026-12-12-formation.gif)

In 1995 every unit drives at its own speed. Send a mixed group anywhere and
the Humvees are there long before the tanks, and dead before them too. There
are now two orders that the original didn't have. Press `Q` and click, and the
selected units fight their way there, each at its own pace. Press `E`, and
they go in formation, at the pace of the slowest: tanks in front, soldiers
behind them, artillery at the back. Small squares show where each will stand.

The clip is the same attack both ways, by the 1995 rules: 13 units against
four light tanks that hold their ground. With `Q`, seven are left. With `E`,
twelve. In 24 attacks of that kind, about six were left on average with `Q`,
and about ten with `E`.

The orders came from somewhere else: commanders for the computer, called
brains for now. Each has its own idea of how to fight. One hunts, as the
original's computer does, one waits in ambush, one goes round the side, one
pulls back whoever is badly hurt. A tournament gives both sides the same army
and plays thousands of battles. With a hundred points for winning them all,
the eight came out like this:

| | 1995 rules | Long Guns | Long Guns, night and suppression |
| --- | --- | --- | --- |
| In formation | **66** | **65** | **61** |
| In ambush | 50 | 55 | 58 |
| Together, by short bounds | 54 | 49 | 49 |
| Careful, the hurt pull back | 48 | 50 | 54 |
| Each at its own pace | 50 | 46 | 40 |
| Fast ones ahead as scouts | 51 | 45 | 42 |
| Some round the side | 45 | 42 | 41 |
| The original's hunt | 35 | 50 | 56* |

<sub>* Not quite fair: in the dark, the computer's hunters know where the
enemy is.</sub>

Formation isn't the answer to everything. Riflemen and rocket soldiers who
stay where they are beat the same number sent at them, whoever leads the
attack.

Going round the side ought to work better than that, so there's a new option,
`--side-armour`: shells and rockets do half as much again to a tank from the
side, and twice as much from behind. It made next to no difference: tanks
that stand and fight turn to face their enemy, and few shots land on a side.

With Long Guns, units also choose how near to fight by whom they're after.
Tanks shoot it out from afar but close in on a Humvee, and a rifleman runs up
to a rocket soldier. The first version won more battles and looked like a
success, until a different test showed riflemen beating most tanks at the same
price. They had learned to stop just out of reach of the tracks.

`td-game --battle Armour --brains Formation,Hunt` shows two brains fighting,
with lines to where each is sending its units, and `--brains me,Formation`
puts the player in command of one side. The brains don't play the campaign
yet, or build anything.

## 2026-12-12: Drones

![By night, two soldiers send up a small drone; in the round patch it sees, Nod's tanks and soldiers glow white. A second drone drops grenades on the riflemen, and a third flies into a tank, which starts to smoke](devlog/2026-12-12-drones.gif)

Rocket soldiers lying in the dark, with sights that reach 12 cells, needed an
answer. It's two soldiers with no weapons and a small drone: one throws it,
the other flies it. Either side can train them from mission 5, with
`--new-units`.

There are three kinds, one in the air at a time. The recon drone goes up to 14
cells away and shows what's below it, by day or night, through a thermal
sight. The attack drone is for tanks: it flies into what it's sent at, or
waits over open ground for the first vehicle to pass. The bomber is slow,
carries four grenades and comes home for more. Press a key and click, and then
every click flies it.

Rifles and machine guns can bring a drone down. At first they never missed,
and no drone got to where it was going. Now a shot from close by hits about
one time in seven.

A drone left on watch comes home when its battery is low, gets a fresh one and
goes back. That worked so quietly that the batteries seemed never to run out,
so the game now says more. There are two beeps when a battery gets low, and a
faint red ring round the drone that runs down with it. A small sign over the
team shows that theirs is up. The first try, a battery over every drone, was
accurate and very distracting.

The computer doesn't fly them yet, they make no sound in the air, and all
three kinds share one picture.

## 2026-12-12: The Remastered sidebar, and seven hours of music

![A GDI base in the Remastered art, with the Remastered sidebar: the radar, the repair, sell and map buttons, four tabs, and three columns of buildings to choose from, one of them being built. A truck stands on the repair bay](devlog/2026-12-12-sidebar.png)

With `--art remastered`, the sidebar is now the Remastered Collection's as
well: tabs for buildings, soldiers and vehicles, three pictures across, and as
many rows as the window has room for. The fourth tab, for special weapons, is
empty until those are ported. Everything in it is read from the player's own
copy of the game. The Remaster's layout files couldn't be read, so the places
were measured from the pieces, and may be a pixel out here and there.

The classic sidebar grew too. It has always shown four pictures in each
column, however tall the window; now it fills it. And it can be scrolled down
with the mouse over it, which in rustydawn had never worked.

The music can come from the Remaster too: its new recordings and bonus tracks,
and, for those who want them, Red Alert's. That's 113 pieces, about seven
hours, in random order, each played once before any comes again. Choose it
with `--music`, or under Options, then Extras. The 1995 music is still the
default.

Playing also turned up a gap. The repair bay could be built, but nothing could
be sent to it. Now vehicles and helicopters can, and are mended a step at a
time for as long as the money lasts. Five new test maps play the same in the
original game's code for 4,000 ticks. Right after that came an Orca that
wouldn't be picked: the one that comes with a helipad at the start of a
mission couldn't be clicked until it had flown once. The cause is the order in
which the original puts the two on the map. That order stays, and the mouse
now looks harder.

## 2026-12-12: Two armoured trucks, and mission kills

![An armoured truck full of soldiers drives towards a rocket soldier lying in wait. His rocket stops it: it smokes, a red and white striped box appears round it, and five soldiers get out. A second truck deals with him, and an engineer walks up and gets the first one moving again](devlog/2026-12-12-trucks.gif)

GDI has two more vehicles of rustydawn's own: armoured trucks that carry five
soldiers, who get in and out at the back, and that can fire flares at night.
One has a heavy machine gun, for soldiers and light vehicles. The other has a
grenade launcher that fires three at a time. Any tank beats either.

In 1995 a vehicle was either fine or gone. With Long Guns (see below) there's
something in between. A rocket or shell that doesn't destroy a vehicle may
stop it for good, and the harder the hit for its size, the likelier that is.
Its gun still works, whoever it carried climbs out hurt, and it stays there
smoking until an engineer comes. He isn't used up by it. In the clip, both
trucks are stopped by a rocket each, and one of them is mended.

It settled an argument, too. Until then nothing beat the Abrams at the same
cost. Now rocket soldiers do.

There's a map to try all this on: `td-game missions/PROVING.INI`, the Proving
Ground, has a GDI base with $20,000, a different kind of enemy at each edge,
and nothing to win or lose.

Trying it out showed that soldiers couldn't be sent aboard anything with the
mouse. The cursor said they could, but the click only selected the truck. The
test scripts give their orders directly, so they had never noticed. Clicks now
do what the cursor says. And as in 1995, a click on an enemy shows its health,
and a right click lets go of what's selected.

## 2026-12-12: Long Guns

![Three light tanks cross a field towards five riflemen, with three rocket soldiers lying behind them. Rockets fly the width of the picture; two tanks stop and smoke, one of them blows up, and the last gets in among the riflemen before it's hit](devlog/2026-12-12-long-guns.gif)

Long Sight let both sides see much further than they could shoot. Long Guns, a
new option, lets them shoot that far: guns, missiles and artillery reach about
twice as far as they did. Shells and bullets miss more at a distance and do up
to twice the damage close up, so it still pays to close in.

The rocket soldier gained the most. If he stands still for three seconds, he
lies down and sets up. Then he outranges a tank, hits three times as hard, and
has a thermal sight at night. On the move half his rockets miss, and so do
they when shots land near him, so he wants riflemen in front of him.

Both sides also choose their targets better. The original gives a target the
same worth whoever is looking, and of those in range takes the last one it
finds. With Long Guns, they take the one that does the most harm for the time
it takes to kill, so a tank shoots at the rocket soldier before the buggy.

To see whether any of this was fair, there's now `td-headless bench`. It
fights every unit against every other at the same cost, and a set of mixed
battles, without graphics: about 18,000 battles in ten seconds. Given to one
side only, the new way of choosing won 2,545 mixed battles and lost 1,455.

The benchmark also found a crash. When a vehicle blows up, the blast can kill
the soldier who shot it, while others caught in it are still turning on him.
The original goes on reading a soldier who is no longer there, and gets away
with it. rustydawn found an empty place and stopped. Now he stays readable a
little longer.

With the option off, nothing changes: the test maps match the original as they
did before.

## 2026-12-11: Thermal sights

![By night, Nod's soldiers come over a river towards two Abrams, glowing white in the dim green of a thermal sight; then a flare goes up, the colours come back, and the tanks open fire](devlog/2026-12-11-thermal.gif)

In 1995 a rifleman saw one cell around him and a tank three or four. On a
640×400 screen that was enough. On today's, two tanks can pass a few lengths
apart and never know. So there's a new option, Long Sight: everything on the
ground sees three times as far, or a little past the reach of its gun,
whichever is further. Nod gets the same.

At night that's halved, except where an Abrams is looking. Its gunner has a
thermal sight: a narrow beam, 14 cells long, wherever the turret points. The
ground in it is a dim grey-green, and the enemy's soldiers and engines glow
white. Light to see by overrules it, so under a flare everything has its own
colours again. With nothing to shoot at, the turret sweeps from side to
side, and when it finds someone it stays on them. From the flank, an Abrams
at night is as blind as anyone.

It's fair, too. The original's computer sees the whole map. With Long Sight,
in the dark, it can only fire at what its own side can see: it has to come
close, or wait for a flare, or for the flash of a gun.

Night Watch now always has Long Sight, and it has changed in other ways. The
village is by the river, where the fighting is, and its windows are lit. Nod's
scouts are at the ford within seconds. The Abrams come sooner, with a
stronger gun, and the .50 beside it now stops a squad. And the villagers are
on GDI's side: they carry pistols, and in the first version they had been
quietly opening fire on the Humvee.

Tanks that are badly hurt trail smoke again. They always had, but the smoke was
drawn in a corner of the map.

On a tall window the sidebar's metal now goes on under the power bar, where
there was a black strip.

Last, `--video` records a film of a game, with sound, from a script of
orders and camera moves.

## 2026-12-11: Night Watch, a first mission

![By night, a Humvee's flare lights a river ford as Nod's soldiers and vehicles cross into GDI's riflemen; then at the village crossroads, under a second flare, two Abrams and their soldiers meet Nod's light tanks and a buggy](devlog/2026-12-11-night-watch.gif)

rustydawn has its first mission of its own. `td-game
missions/NIGHTWATCH.INI` gives GDI a village by a river, at night, with a
few soldiers and a Humvee. Nod comes over both fords. Somewhere to the
west, two Abrams are on the road.

The Abrams is the first unit the original never had. Its art was modelled in
code and rendered in Blender, its guns' sounds are public domain
recordings, and all of it comes with rustydawn. The classic art isn't left
out: the pictures are shrunk to 1995's size and colours as the game
loads. Between the medium tank and the mammoth in size, strength and
price, it's an option (`--new-units`) that puts it on GDI's sidebar from
mission 9.

Beside its main gun is a .50 for soldiers. In the original a second
gun fires only when the first can't, so it would hardly have been used,
and in the first fights the Abrams sat among Nod's riflemen while it
shelled a tank. Now the turret swings onto them while the main gun
reloads, and back for the next shell.

The mission was made with the map editor, which has learned triggers,
teams and the mission's own settings: the patrols, the attacks, the Abrams'
arrival, and how it's won and lost. A map can also say it's always played
at night.

It paid for itself before it was finished. Played by the original game's
code as well, the same map came out differently after a minute: when a
base is attacked, the original breaks up its least important teams for two
minutes, and here it was one. That's fixed, and the map, by day and
without the Abrams, is now one of the test maps.

The fords were good for more. Crowd one with soldiers and vehicles of both
sides, hand out random orders, and compare with the original: that found
three more differences. Reinforcements sent somewhere new could turn back to
where they had first been going. A computer vehicle waited until it had
stopped before asking a friend to clear the way. Soldiers took a vehicle that
was still rolling for a parked one, and went around. All are fixed. Units that
give up on a blocked ford and set off for the other one, though, are the
original's own idea.

Still to come: at night the Abrams sees no further than any other tank, and
misses much of what it fires at. Thermal sights are next.

(The clip is of the first version. The mission has changed since; see the
entry above.)

## 2026-12-11: A tank battle, made in the editor

![In the map editor a road, trees, sandbags and a church go down, then GDI's tanks on the left and Nod's on the right; then the battle by night: two Humvees' flares light the ground as the two sides meet on the road, firing, burning and blowing up](devlog/2026-12-11-tank-battle.gif)

The map editor can fill a map now: buildings, vehicles, soldiers, trees,
Tiberium, walls, craters and waypoints. Pick something in the panel and
click to put it down; drag it to move it, `R` turns it, Delete takes it
away. Buttons set whose it is, which way it faces, its health and its
orders. Then press Play. The first thing built for fun with it was a
crowd of tanks fighting it out at night, so the clip above does the same:
an editor map, with two Humvees sending up the flares.

The original is careless with maps. Two tanks in one cell it stacks, and
what doesn't fit it may leave out without a word. The editor refuses
both, and says why ("A wall is in the way.").

As before, the real game is the judge. Two bases and a village, made
entirely with the editor, play the same in the original game's code for
3,000 ticks. On the game's own missions, the editor sees the same
units, soldiers, buildings and trees as the game loads, 10,692 of them,
but for two that the original changes itself.

The tank battle found two bugs. Night lighting crashed the game when a
burning tank blew up: for one tick its fire has lost the tank it was
stuck to and is nowhere on the map, and the lighting looked up the
ground there. And when a flame tank exploded while already smoking, its
own blast started a second puff of smoke, which the original doesn't
have. Nothing to see, but enough for the two versions to disagree. Both
are fixed, and the battle is now one of the test maps.

Missions also start where they should. Each has a home waypoint for the
first view, and until now td-game looked at the middle of the map
instead.

Still missing is a way to win or lose. Triggers and teams come next,
with the mission's own settings, and then a first new mission.

## 2026-12-11: A map editor

![The map editor: the sea is painted along the bottom of an empty map, then a beach, a crossroads, cliffs, bare ground and boulders, each piece picked in the panel on the right; a piece put down over the road is taken back with Undo](devlog/2026-12-11-editor.gif)

rustydawn has the beginnings of a map editor. `td-game --edit MYMAP.INI`
starts a new map, or opens one; `--from SCG01EA` starts from a copy of a
mission. The terrain comes first: pick a piece in the panel and paint.
The pieces are the original's own, the same shores, rivers, bridges,
cliffs and roads its missions were built from, and they're put down the
way EA's own map editor does it (its source was released with the
Remastered Collection's). They don't join up by themselves; matching a
shoreline is the mapmaker's job, as it was in 1995. The right button
takes a single cell of a piece, for patching seams.

Maps are saved in the original's format, so they aren't tied to
rustydawn. An edited copy of GDI's first mission and two new maps (with a
few units written in by hand) were run in the original game's code, and
it played them the same as rustydawn did, tick for tick. The editor also leaves alone what it
doesn't understand yet: every map in the game data that loads, 98 of
them, comes back byte for byte when it's opened and written again.

Opening a mission in it shows what the player never sees. Outside the
playable part of GDI's beach landing there's more road, and a place for a
base ringed with sandbags.

A new map is empty for now, with nobody on it to play. Next come units,
buildings, trees, Tiberium and walls, then the triggers and teams that
make a map a mission.

## 2026-12-11: Soldiers climb aboard, and Orcas of your own

![Three GDI riflemen run to an APC and climb in, its pips under it filling one by one; then a rifleman and a grenadier board a transport helicopter, its pips filling too](devlog/2026-12-11-boarding.gif)

Soldiers can board transports now. Select some infantry and click your
APC or transport helicopter, and they run to it and climb in, five at
most. The pips under a selected transport fill as they board, and
engineers and civilians get pips of their own colours, as in 1995.
Click the transport itself and they get out again. Boarding is a
conversation over the original's radio, and it's ported message by
message: the soldier says hello and asks to dock, the APC turns its back
to the soldier and opens its door (a helicopter has to be on the
ground), the soldier is told where to go and reports being in, and the
door shuts once it's full.

![GDI's base: an Orca flies in from the map's edge and lands beside the two helipads; the pads' Orcas take off, one rocketing a Nod power plant and the other a harvester, and they fly home, one landing beside a pad the new Orca has taken; their pips show the rockets used and loaded again](devlog/2026-12-11-orcas.gif)

The helipad builds Orcas for you now. Each pad comes with one, and a pad
that's taken still builds: as in the original, the new Orca flies in from
the side of the map nearer the pad and lands beside it. Orcas attack
what you click, fly home when their six rockets are gone, rearm on their
pad (a pip comes back at a time) and are ready again. Click a free
friendly helipad to send an Orca there. One find on the way: the new
Orca lands by the pad, not by itself, which the original game's memory
showed when the two versions first disagreed.

Aircraft don't lift the shroud, a surprise when first noticed. It turns
out to be the original: every aircraft's sight range is 0, and nothing
in their code looks around as they fly, so an Orca over unexplored
ground shows nothing and can't be seen there. (For this clip the map
has a communications centre in the middle to uncover the route.) Later
games let aircraft see, and a transport flying in could find a SAM site
the hard way, so that's now an extra: **Aircraft Sight**, in Extras (or
`--aircraft-sight`), lets your aircraft see 3 cells around them as they
fly, mapping the ground under their route.

Since the last entry, too: the game opens maximized, remembers its
window and zooms out to half size, and the hovercraft carries its
passengers on deck, as in the original, instead of arriving empty.

Both clips are from test maps written for the port, with the same orders
played in the original game for comparison; they're reduced to 64
colours.

## 2026-12-11: The Remastered art

![GDI's first mission, the beach battle: a divider sweeps across the picture, leaving the 1995 art behind and the Remastered Collection's in front, with the gunboat shelling the Nod turret](devlog/2026-12-11-remastered.gif)

The Remastered Collection redrew Tiberian Dawn at 128 pixels a cell,
against the original's 24. rustydawn can now draw the map with that art:
`--art remastered`. The 1995 art stays the default.

The new art sits in the Remaster's own archives (MEG files) in its install
folder. The terrain is a picture for each cell. Each unit, soldier,
building and effect is a ZIP of frames, numbered like the original's
frames, with a note saying where the frame sits on a canvas 16/3 the size
of the original's. So nothing had to change about what gets drawn, or
where: the game still works out each shape, frame and position as the
original does, and only the pixels come from somewhere else. Anything
the Remaster has no picture for is drawn in the classic art, and the HD
pictures are smoothed when zoomed out.

House colours took some puzzling. The new art paints its team areas green,
and a settings file says how far each house shifts that green's hue,
saturation and brightness. Taken at face value, GDI's numbers turned it
orange, not gold. The shift works on linear light, not on the numbers
stored in the pictures. Done that way, GDI comes out the gold the Remaster
uses for GDI on the radar, and Nod's vehicles and buildings come out
blue-grey and red.

The night look, flares and flare shadows work on the new art without
changes. Nothing of the Remaster's art is in the repository: it's read
from the player's own install. Still classic for now: the shroud's soft
edges, which look blocky against the HD ground, and the selection boxes
and health bars. The shore's water doesn't move yet either. After those
come the ideas this was for: lights inside buildings, and shading.

The clip is the beach battle of GDI's first mission, recorded twice, once
in each art, and wiped from one to the other. It's reduced to 256
colours, which costs the HD art some of its subtlety.

## 2026-12-11: Suppression, force fire, and what glows

![At night, GDI's gunboat shells a Nod turret above the beach: its rockets burst on the turret in the dark, while the turret's fire keeps GDI's soldiers on the sand pinned flat](devlog/2026-12-11-suppression.gif)

How should suppressive fire work at night? Raking a treeline you know
is held, a few bursts into the dark? Or returning fire where you saw a
muzzle flash, though you can't make out who fired? They're different
situations, so there are now three pieces.

**Force fire.** Ctrl and a click fires at the ground, or at anything, even
your own side. That's the original's, but it had been left out with the
other keyboard modifiers. Now it's ported, quirks and all (Ctrl on
tiberium still just walks there), and checked against the original game.
It fires until you give another order, as in 1995, so you choose when to
stop.

**Return fire at the last known spot.** With fog or night rules, a
target that goes dark used to draw your unit after it, into the dark,
which is how units wandered into turrets. Now your soldier or vehicle
puts three shots, which scatter, where it last saw the target, then
waits for something it can see.

**Suppression**, a new switch in Extras (or `--suppression`). A shot that
lands within two cells of enemy soldiers pins them, hit or not, for at
least three seconds, and steady fire keeps them pinned. Pinned soldiers go
flat (crawling, if they were moving), fire half as often, and their
shots scatter. It works for both sides, and lying flat already halves
the damage a soldier takes, so pinning can save soldiers too. Vehicles
aren't pinned. In GDI's first mission it makes a real difference: Nod
holds out noticeably longer.

**What glows shows.** When the gunboat shelled a turret in the dark, the
rockets' glow lit the turret, but no blast was drawn. The fog hid the
explosions, while the night lighting still used them. Now explosions,
fires, muzzle flashes and shots in flight show on any ground you've
mapped. They're the brightest things on a battlefield at night. Units stay
hidden. A building destroyed out of sight is forgotten at once, since
you'd see it go up.

The clip is GDI's first mission at night with suppression on: the gunboat's
rockets land on the Nod turret, and the turret's fire keeps GDI's soldiers
on the beach pinned flat. It's scaled up 1.5× and reduced to 64 colours.
With every extra off, the game still plays exactly as the original, tick
for tick.

## 2026-12-11: Extras in the Options menu

![The Options menu over GDI's beach landing by day, with a new Extras row; the Extras dialog with Look, Fog of War and Night Rules; Night Rules switched to Night, and the map behind goes dark under the fog](devlog/2026-12-11-extras.gif)

The night look, fog of war and night rules were only command-line flags.
Now they're in the game: Options, then Extras, a new row under Abort
Mission. The dialog is drawn like the original's, in its art, with three
switches:

- **Look:** Day, Night or Night Vision. It changes at once, behind the
  dialog, as `L` does. It's only the look: the game plays the same.
- **Fog of War:** On or Off.
- **Night Rules:** Off, Night or Night Vision. Your units see less in the
  dark and flares light the way. They bring the fog, and the night look if
  it was day.

A line under the switches says what the lit one does. A change of rules
takes effect when the game goes on, as an order like any other, so a
recorded game says when it happened (`100 rules fog`) and replays it.
Your choices carry on to the next missions and are kept for next time in
`extras.ini`, apart from the original's `CONQUER.INI`. Flags given at
launch, or a command log's own rules, still come first.

The point is to let people try these out and say what they think, without
having to know the flags. With everything switched off, the game is the
original's, tick for tick.

Trying night rules over a whole mission also turned up a crash in the flare
shadows from earlier today. Under fog, a building destroyed out of sight is
still drawn as last seen, and the shadows asked the game where it was. They
now leave out anything gone, and any building not in sight.

The picture is put together: the menu and dialog are drawn by td-headless
(the same drawing as in the game) and laid over two frames of the game,
by day and with night rules, at the same moment.

## 2026-12-11: Shadows from flares

![GDI's soldiers among pine trees at night under a flare: each tree and soldier casts a shadow away from the flare, and the shadows swing round and stretch as the flare drifts and sinks](devlog/2026-12-11-flare-shadows.gif)

With the night look on, everything near a burning flare now casts a shadow
away from it: trees, soldiers, vehicles, boats and buildings. The shadows
swing round as the wind carries the flare and stretch out as it sinks.
Soldiers and trees stretch along the ground, further the further they stand
from the flare and the lower it hangs. Vehicles and buildings cast their
outline, moved away from the light. In a shadow only the moonlight falls,
so shadows are darkest near the flare and fade out at the edge of its light.

Each shadow is the thing's own picture, drawn dark on the ground and skewed
away from the flare. Bevy's sprites can't skew, but a turn, a stretch and
another turn can make any skew, so each shadow is a sprite turned inside a
turned and stretched parent.

The original art has its shadows painted in, all falling the same way,
which looked wrong next to shadows that move. So each picture with a painted
shadow is kept in two parts as well: the thing, and its shadow. In a
flare's light the painted shadow fades out as the flare's takes over.

It's only a look: the game plays the same with or without it. The clip is
the second flare from the flares entry, closer in and scaled up 1.5×.

## 2026-12-11: Night rules

![GDI's landing on the beach at night: a Nod gun turret in the dark fires on the soldiers coming ashore, and the gunboat offshore shells it back](devlog/2026-12-11-night-rules.gif)

The night look was only a look. Now it can be a night to fight in:
`--night` brings the fog of war with it, and your units, soldiers and
aircraft see half as far as by day. With `--night-vision` they see three
quarters as far. Your buildings keep their lights on and see as by day
while the power holds. Since your side doesn't shoot at what it can't
see, the dark cuts how far it can fire, too.

Flares work differently from the fog entry below. A flare lights the
ground 7 cells round as it pops, down to 3 as it falls. Lit ground is seen
by any of your units whose daylight sight reaches it, rather than the flare
showing its whole circle. Fire one a few cells ahead of your troops, or
move up into its light.

The first try showed a problem: Nod's turrets, which see everything as
the computer's side always has, picked off units that couldn't see them.
So a shot now gives the shooter away. Whatever fires at night shows to
your side for two seconds, if any of your units is within 10 cells: a
muzzle flash carries further than a soldier can be made out. Your units
fire back at the flash, but those shots, and shots at a building
remembered from earlier, scatter the way the original's inaccurate
weapons do. In the clip, a turret in the dark opens up on the landing
party, and the gunboat, which can't see that far, answers it anyway.

All of this is off unless you choose it. With it off, the game is the
original's, tick for tick. Next ideas: suppressive fire that pins soldiers
down, the computer's side playing by the same rules, and moving shadows
from flares.

## 2026-12-11: Fog of war

![GDI's first mission at night with fog of war: the army waits in the dark; a flare goes up, and the ground around it opens up to show Nod soldiers among the trees](devlog/2026-12-11-fog.gif)

Tiberian Dawn has no fog of war, only the black shroud: once you've
explored ground, everything on it stays in plain view, even with none of
your units nearby. Fog of war is now an option (`--fog`), off unless you
choose it. With it on, explored ground your side can't see right now is
dimmed: the ground still shows, and the enemy's buildings as you last saw
them, but not their units. A building destroyed out of sight stays until you
look again; one put up out of sight isn't there until you see it.

What you can't see you can't click on, and your units won't shoot at it.
Order an attack on something hidden and the attacker closes in until it can
see. Units see as far as their guns reach, up to five cells, so artillery,
rocket launchers, the gunboat and the Obelisk, which fire further, need
something else to spot for them.

That's where flares come in. In the clip, the army waits at night with
nothing showing beyond the trees around it. Then a Humvee's flare pops,
the ground opens up for nine cells round, and there are Nod soldiers out
there. While the flare burns, your side sees everything under it, and the
ground it lights is mapped for good.

The computer's side still sees everything, as in the original. With the
fog off, the game plays exactly as before, tick for tick. A game recorded
with fog says so in its command log (`rules fog`), and replays with it.
Next: night rules, in which your units see less in the dark.

## 2026-12-11: Flares

![Two flares over GDI's first mission at night: a Humvee's flare climbs on a smoke trail, pops and lights the troops below, then a second goes up beside it](devlog/2026-12-11-flares.gif)

Another extra for the night: flares. With night lighting on (`L`), select a
GDI Humvee or a Nod buggy and press `F`. A faint circle shows how far each
one can send a flare, and the cursor turns to the air strike target where
one can go. Click and the nearest ready one fires: the flare climbs on a
trail of smoke, pops, and hangs there for twenty seconds, lighting the
ground below. The light is widest just after the pop and closes in as the
flare sinks and drifts on the wind, until it sputters out. Then the unit
reloads for 45 seconds (a little clock on it while you aim). Shift+click
sends another straight away; right click, Escape or `F` stops aiming.

The flare has no art of its own, just a sputtering point of light and its
smoke, which runs ahead downwind. The wind is the mission's, swinging
slowly back and forth, so every flare drifts the same way.

For now a flare only lights the map: what you can see is still the
original's. Flares are part of the game's record all the same, so saves
keep them and recorded games replay them, ready for an optional set of
night rules in which units see less in the dark and a flare shows what's
out there.

## 2026-12-11: Night

![GDI's first mission at night: a Nod gunboat's shots light the river and the shore, and explosions light the rocks round a burning Nod tank](devlog/2026-12-11-night.gif)

An extra the original never had: the battlefield at night. Press `L` while
playing (or start with `--lighting night`) and the map goes dark blue, lit
only by what happens on it. Gunfire flashes, explosions and napalm flare
and fade, wrecks and buildings burn with a flicker, and rockets glow as
they fly. Bases keep their lights on, and they flicker and drop out when
the power runs short. Tiberium glows a faint green.

Press `L` again for night vision:

![The same fight through night vision: the whole picture in amplified phosphor green](devlog/2026-12-11-night-vision.png)

It only changes how the map looks. The game plays exactly as before, and
nothing hidden is given away: light only comes from places you've already
seen, and the shroud stays black. Shift+`L` swaps the smooth light for a
blockier one that falls in whole pixels, like the art.

The clip is GDI's first mission, played by its command log: a Nod gunboat
shelling the shore. The game can now save a screenshot after every step
of the game (`--frames`), which is how clips like this are made.

## 2026-12-11: Engineers capture buildings

![A test map: a Nod power plant just captured, now in GDI's gold, and a GDI engineer reaching the red Hand of Nod to take it too](devlog/2026-12-11-capture.png)

Engineers capture buildings now. Before, they couldn't: over an enemy
building the cursor stayed an arrow, and a click did nothing. Now the
cursor turns to the original's marching chevrons, and the engineer walks
in and takes the building. Its power, its stored Tiberium and its factory
go to you. The announcer says "Nod building captured", and a captured
barracks or factory keeps making its old side's units, so you can train
Nod's soldiers from a Hand of Nod. The computer's engineers go after your
buildings the same way.

Three new test maps run the same captures in rustydawn and in the
original game, and every tick comes out the same. One of them checks the
helicopter parked on a captured helipad: it isn't captured with the pad,
and flies off.

## 2026-12-11: Game Controls

![The Sound Controls over a paused mission: music and sound volume sliders, the list of tracks with their lengths and names, stop and play, shuffle and repeat](devlog/2026-12-11-sound-controls.png)

The Options menu's Game Controls button works now. It has the original's
sliders for game speed and scroll rate, and leads to two more dialogs.
Visual Controls sets brightness, colour, contrast and tint, and the
whole battlefield changes as you drag. Sound Controls sets the music and
sound volumes, lists the music to pick from, and turns shuffle and
repeat on or off.

The settings are kept between games in `CONQUER.INI`, as the original
kept them, and under the same names. The original had a small bug there:
it saved brightness and contrast one way and read them back another, so
anything but the middle setting drifted a little every time you started
the game. Here they come back as you left them.

## 2026-12-11: Saving and loading

![The Options menu over a paused mission: Load, Save and Delete Mission, Game Controls, Abort Mission, Resume Mission and Restate](devlog/2026-12-11-options.png)

The Options tab works now. Clicking it, or pressing Space or Escape,
pauses the game and brings up the original's Options menu over the
battlefield. From there you can save the mission under a name you type,
load a saved one, delete old saves, see the objective again (with its
briefing movie), or abort or restart the mission. The main menu's Load
Mission works too, and `--load 3` starts straight into save number 3.

A saved game picks up exactly where it left off. A test saves missions
partway, including one in the middle of a battle with shots in the air,
loads them back, and checks that the game then plays on tick for tick
the same as if it had never been saved. A save is about 40 KB.

The dialogs are ported from the 1995 code: the same boxes, buttons,
scrolling list and description box, even "(old)" beside saves this
version can't load. One 1995 bug is fixed, as the Remaster fixed it: in
the "abort the mission?" box, Cancel used to restart the mission just as
Restart did.

## 2026-12-11: Bevy draws the map

Until today the game drew its map the 1995 way: every frame, the whole
battlefield was painted pixel by pixel into one big picture, which was
then handed to the graphics card. Now the graphics card does the drawing.
The ground is cut into tiles that are painted once and only repainted
when something changes there, such as a crater, a wall or Tiberium
spreading. Every unit, building, explosion and bullet is a sprite of its
own. Drawing the map now takes about 0.2 ms a tick instead of about 6,
which leaves plenty of room for bigger screens and, later, the
Remaster's HD art.

Two things look a little different. Units glide smoothly between the
game's 15 steps a second instead of hopping, though the game itself
moves them exactly as before. And shadows and the dark edge of the
shroud are now see-through, as dark as the original's but without its
slight olive tint. If you'd rather have it the 1995 way, `--stepped`
turns the gliding off and `--classic-drawing` brings back the exact
original picture.

## 2026-12-11: The endings

![Nod's last choice: a satellite's view of the White House, the Eiffel Tower, Big Ben and the Brandenburg Gate in four parts, "Select a target" beneath](devlog/2026-12-11-endings.png)

The campaigns have their endings now. Win GDI's fifteenth mission and
the final movie plays, then the last score screen, then GDI's ending
and the trailers. Win Nod's thirteenth and, after the score and Nod's
final movie, Kane speaks over a satellite's view of four cities. When
he's done, "Select a target" types out and you pick which city's ending
you see.

After the trailers the game goes back to the title and the main menu,
ready for another campaign, as it did in 1995.

GDI has a second final movie, for when the ion cannon destroys Nod's
temple. The ion cannon isn't in the game yet, but the game already
keeps track of it, so that movie will play once the ion cannon is added.

## 2026-12-11: The title screen

![The main menu over the title picture: a mushroom cloud either side of a stone-textured panel of green buttons, the Command & Conquer logo beneath](devlog/2026-12-11-title.png)

The game has a front now. Run it without naming a mission and you get
Westwood's logo, then the title picture with the main menu over it,
while the map music plays. Up and Down move between the buttons, and
Return or a click picks one.

Start New Game goes to the choice of side: GDI's eagle and Nod's
scorpion turn on a globe behind static, with the names typing out
underneath. Click one and its announcer speaks. Then comes that side's
first briefing and its first mission. Intro & Sneak Peek plays the
introduction and the trailers, and Exit Game fades out and quits.

The very first time you run it, the game plays the introduction and
goes straight to choosing a side, as the 1995 game did after it was
installed.

The buttons for what isn't ported yet (the Covert Operations missions,
loading a game, multiplayer and the internet) just say so for now. The
source has one more button, Bonus Missions, but it comes from a later
build than the game's files: where its label should be, the string table
says "C&C Outtakes Credits Theme". So the menu is the version without it.

## 2026-12-10: Music

Frank Klepacki's soundtrack plays now. A mission starts with "Act on
Instinct" once its movies are over, and the soundtrack carries on from
there in the original's order, "C&C Thang" next. Each movie fades the
music out over a second. The score screen has its victory tune and the
map of the world its own, both looping as they did, and after a defeat
the replay question waits in silence, as it did in 1995.

The game follows the original's own rules for what plays when. If your
copy includes the Covert Operations music, those pieces are in the list
too. M mutes the music along with the sounds.

## 2026-12-10: The movies

![The GDI general's briefing for the first mission, a map of the beach landing on the screen behind him](devlog/2026-12-10-movies.png)

The movies are in. A mission now opens as it did in 1995: the general's
briefing, then the hovercraft landing on the beach. Winning plays the
mission's victory movie before the score screen, and losing plays its
defeat movie before asking whether to try again. A replay skips the
briefing, as the original does. Escape skips a movie.

They're decoded from the game's own VQA files, all 101 of them across
the three discs. Each frame is drawn on every other line of a double-size
screen, with the odd lines left black, which is how the 1995 Windows game
showed them. The palettes are brightened by the same 15%, and the
pictures keep time with the sound.

The briefing box with the mission's objective now only comes up for a
mission that has no briefing movie, which is when the original showed it.

One thing is missing from the Remastered Collection's files: each movie's
table of blended colours, which the 1995 game used to fill in the pixels
between the movie's own across each line. Without it the original code
would leave every other column black too. The port works the tables out
from each movie's palette, with the routine the 1995 game used to make
them.

## 2026-12-10: Nod's score screen

![Nod's score screen: the scorpion logo, infantrymen over the casualty bars, and a factory going up in flames](devlog/2026-12-10-nod-score.png)

Nod's wins get their own score screen. The background builds up as GDI's
does, and then Nod's scorpion dissolves in at the top left, a pixel at a
time. Your money counts up first, before the casualties.

The casualties are bars for GDI, Nod and the civilians, with a row of
five infantrymen standing over each. As a bar grows past a soldier, he
falls, each in one of the game's death animations. For the buildings
lost, a commando runs from a factory. It shudders as it takes damage, the
screen shakes, and it goes up in flames before the three counts tick up.

The Remastered Collection shakes only its own view now, so the port
shakes the screen the 1995 way, up and down a line at a time.

One fix to GDI's screen came out of reading this code again: the original
pauses for a second twice after the total score, and the port had only
paused once.

## 2026-12-10: The map of the world

![The map of Europe after GDI's first mission: GDI's territory in yellow, Nod's in red, crosshairs closing in on Estonia](devlog/2026-12-10-map.png)

After the score screen, the map of the world chooses where you fight next.
A grey earth fades in and takes colour, and then the map of Europe shows
the territory each side holds. GDI's latest advance dissolves in from the
top, then Nod's. Crosshairs close in on the next targets while the
borders blink, and you click a country. It lights up, the rest of the map
darkens, and its statistics type out beside it: population, capital,
government and the point of conflict. The country you pick decides the
next mission, so the campaign's branches are now yours to take.

As in the original, the click is checked against a second picture of the
same map with each country in a colour of its own. Clicking somewhere
that isn't a choice gets a disapproving buzz.

The 1995 Windows game also showed a spinning globe, with "READING IMAGE
DATA" and "ANALYZING", before the map. That animation isn't among the
Remastered Collection's files. Without it, the original's own code goes
straight to the map, and so does the port. For the campaign's final
choice, the port uses the DOS version's map of Bosnia, which has its
words drawn into the picture.

Nod's wins now go to the map of Africa too. Its score screen is still to
come.

## 2026-12-10: The score screen

![GDI's score screen after the first mission, a name being typed into the hall of fame](devlog/2026-12-10-score.png)

Between "Mission Accomplished" and the next briefing comes the score
screen. The background builds itself up to the GDI eagle. Your time,
leadership and efficiency count up with a beep per step, the total
follows, and then come bars for each side's casualties and buildings lost.
A spinning counter tallies your money, and the hall of fame asks for your
name. Each letter you type swoops in from the right. The hall of fame is
saved for next time.

The figures follow the 1995 formulas. Leadership weighs what you still
have in play against your losses. Efficiency is the money left against
what you had and harvested. The total runs from 46 to 100, times the
mission's level plus one.

The look is the 1995 game's too. It drew the picture at 320×200, doubled
its width by blending neighbouring colours, and left every other line
black. The text was printed at full resolution over the top, each letter
first in white. The port does the same steps, so the screen looks as the
original did.

Nod's score screen has its own graphs (infantrymen falling and a factory
blowing up), so for now a Nod win goes straight to the next mission.

## 2026-12-10: On to the next mission

![The second GDI mission's briefing box over its map, after winning the first](devlog/2026-12-10-briefing.png)

Winning a mission now leads on to the next. After "Mission
Accomplished", the next mission loads in its place, the map and sidebar
change over, and its objective comes up in the original's message box
under "Mission Objective". The game waits for OK. The first mission
opens with its briefing too.

Some missions let you keep part of your money: the second GDI mission
takes on half of what you had, so winning the first with 2,000 credits
starts the second with 1,000 more.
That's the 1995 game's rule. The Remastered Collection starts each
mission afresh.

Where the original shows a map of the world and lets you choose the
next country, the port takes the first choice for now.

## 2026-12-10: Repair and Sell

![GDI's damaged base in the second mission: the barracks under repair, with the Sell cursor over it](devlog/2026-12-10-repair-sell.png)

The sidebar's last two buttons work. Press Repair, then click a damaged
building of yours. It mends a little every second while a wrench blinks
over it, and the cost comes out of your credits as it goes. Click it again
to stop.

Press Sell and the cursor becomes a dollar sign over anything you can
sell. Click a building and its crew runs out, a soldier for every 200
credits it cost. Then it folds back down, playing its construction
animation in reverse, and you get half its price back. Walls sell too.
A right click on the map leaves either mode.

Walls can be built from the sidebar too. Once placed, a wall belongs to
you, so you can sell it again.

The computer uses the same rules. If it can't afford to mend a badly
damaged building that has been attacked, it may now sell it off instead,
as the original does.

All of it matches the Remastered Collection's game code: a new test map
repairs, sells and sells a wall, and the original and the port agree tick
by tick, down to each click of a button and pile of cash.

## 2026-12-10: The radar

![A GDI base with the radar open, zoomed in on the base](devlog/2026-12-10-radar.png)

Build a Communications Center and keep the power up, and the radar opens
with its animation and hum. If the power runs short, or you lose the
building, it closes again.

The radar shrinks the map's own ground tiles to fit its window. On top of
that:
- buildings are blocks in their side's colour;
- trees, Tiberium and walls are tiny icons;
- soldiers are single dots and vehicles fill their cell;
- four green corners mark your view.

Click the radar to look somewhere else. With units selected, a click sends
them there. The Map button zooms out to the whole map.

It starts zoomed in, as the released source does. The source has a quirk
there: on the first mission of a session it never sets the zoom at all.
That never showed in the original, because the Communications Center can't
be built until the third mission.

## 2026-12-10: The sidebar

![A GDI base with the sidebar out and a power plant's placement grid](devlog/2026-12-10-sidebar.png)

The 1995 sidebar is on screen. The Remastered Collection draws its own
interface and no longer draws the classic one, so this one is drawn from
the 1995 source:
- the tab bar, with the credits counting toward your money (ticking as
  they go);
- the power bar;
- two strips of build pictures. A picture being built wipes round like a
  clock, and it's marked "Ready" when done and "On Hold" when paused.
  Items you can't start yet are greyed out.

Left click builds or resumes, and right click puts on hold or cancels, as
the classic buttons did. A finished building follows the mouse as a
hatched grid, its concrete apron included, white where it may go and red
where not.

Fitting the 1995 game's 640×400 screen to a modern window took some
choices. The sidebar and tabs scale up by 1.5, 2, 3 or 4 to fit the
window's height. The map fills the rest of the window, so a wider window
shows more of the battlefield, and it zooms on its own.

One find along the way: the original means to centre the placement grid on
the mouse, but a function that measures the grid tests its argument the
wrong way round and always answers "no size". So in 1995 the grid hung down
and to the right of the pointer, and it does here too.

![GDI riflemen and jeeps moving out in the first mission](devlog/2026-12-10-gdi1.png)

Where things stand: GDI's first mission plays from start to finish, with
selection, moving, attacking, the original's cursors and its sounds. Under
the hood is the game's logic, ported line by line from the source EA
released and checked against the Remastered Collection's own game DLL,
tick by tick. Every object, every random number and every sound has to
match. All but one of the test maps match it throughout. The campaign
missions mostly match through their first thousand ticks, and a few known
divergences are still being chased.

Next: the map where you pick the next mission.
