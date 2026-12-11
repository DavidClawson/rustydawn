# rustydawn dev log

Notes and screenshots as the port grows, newest first. The detailed record
of what was ported and how it was checked is in [`PLAN.md`](PLAN.md).

> **About the screenshots.** They show the original game's art and text,
> which belong to Electronic Arts, drawn by rustydawn from a copy of the
> game the player owns. They're here only to show the project's progress.
> rustydawn is an unofficial fan project, not affiliated with, endorsed by,
> or sponsored by Electronic Arts. "Command & Conquer" and "Tiberian Dawn"
> are trademarks of Electronic Arts Inc. The repository contains no game
> files.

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
