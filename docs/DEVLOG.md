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

Next: the radar map, Repair and Sell, and the computer's bases.
