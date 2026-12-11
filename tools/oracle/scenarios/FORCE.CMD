# Orders for FORCE.INI: force fire, Ctrl and a click. See README.md.
# The tank shells open ground beside it.
5 select unit 0
5 fire 1366
# A rifleman, Ctrl-clicking tiberium, walks there instead: the original
# won't fire at a cell with an overlay that isn't a wall.
40 clear
40 select infantry 0
40 fire 1560
# A rifleman and the grenadier open up on their own jeep.
60 clear
60 select infantry 1
60 select infantry 2
60 fire unit 1
# The tank turns on the sandbags, then the brick wall.
120 clear
120 select unit 0
120 fire 1430
200 fire 1435
# The jeep fires at the ground, far off, and drives into range.
260 clear
260 select unit 1
260 fire 2000
