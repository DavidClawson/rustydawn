rustydawn
=========

A fan-made port of Command & Conquer: Tiberian Dawn (1995), built from the
source code Electronic Arts released. You need your own copy of the Command &
Conquer Remastered Collection: rustydawn plays with its files, and none of
them are included here.


TO PLAY
-------

Windows: unzip the whole folder, then double-click rustydawn.exe.
  Windows may say it "protected your PC", because the program isn't signed.
  Choose "More info", then "Run anyway".

Linux: unpack it, then run ./rustydawn
  It needs a graphics driver with Vulkan.

If you have the game on Steam, that's all. If it's installed somewhere else,
rustydawn asks for its folder the first time.


NIGHT WATCH
-----------

Night Watch is a new mission: hold a village by a river in the dark, with a
few soldiers, a Humvee and its flares, until two Abrams arrive.

  Windows: double-click "Play Night Watch.bat"
  Linux:   ./play-night-watch.sh

To send up a flare, select the Humvee, press F, and click where you want it.


GOOD TO KNOW
------------

Left click      select, move, attack
Mouse wheel     zoom
F11             full screen
Escape          the Options menu: save, load, game speed, and Extras
L               see any mission at night

Extras has what the original never had: night, fog of war, suppression, new
units. All of it is off until you switch it on.

For the Remastered art on the map, start it with --art remastered.
For the map editor, start it with --edit MYMAP.INI.
--help lists everything else.


IF SOMETHING GOES WRONG
-----------------------

This is an early version. If it crashes, what happened is in CRASH.TXT, in
  Windows: %APPDATA%\rustydawn
  Linux:   ~/.local/share/rustydawn
Please report it, with that file, at
  https://github.com/DavidClawson/rustydawn/issues


LICENSE
-------

GNU GPL v3 (LICENSE), with Electronic Arts' additional terms
(LICENSE-EA-ADDITIONAL-TERMS.md). The source code is at
https://github.com/DavidClawson/rustydawn, and SOURCE.txt says which version
of it this is.

rustydawn is an unofficial fan project, not affiliated with, endorsed by, or
sponsored by Electronic Arts. "Command & Conquer" and "Tiberian Dawn" are
trademarks of Electronic Arts Inc.
