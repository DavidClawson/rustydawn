# Orders for ORDERS.INI. See README.md.
# The tank guards the area it stands in. The first selection plays a voice.
20 select unit 0
20 guard
# Two riflemen guard their area too; the tank stays selected.
40 select infantry 0
40 select infantry 1
40 guard
# Selecting Rambo stops his idle speech; then he stops (and goes back to guard).
70 clear
70 select infantry 4
70 stop
# An enemy tank can't be selected; the jeep and the tank stop.
100 select unit 2
100 select unit 0
100 select unit 1
100 stop
# The guard tower guards (it can't move, so plain guard).
130 clear
130 select building 0
130 guard
# The unarmed civilian can't be given a guard order, but can stop.
160 clear
160 select infantry 3
160 guard
160 stop
