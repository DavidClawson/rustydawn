# Orders for BAY.INI: the player's vehicles and repair bays. See README.md.
# The medium tank goes to be repaired.
10 select unit 0
10 click building 0
# The jeep is sent while the bay is busy: the click selects the bay instead.
150 clear
150 select unit 1
150 click building 0
# Ordered off half done, the tank drives away.
400 clear
400 select unit 0
400 move 1554
# The jeep and the personnel carrier go together: one waits its turn. Whole,
# the jeep makes way. Then the money runs out.
500 clear
500 select unit 1
500 select unit 2
500 click building 0
# The light tank, whole, goes to the other bay and just stands there.
520 clear
520 select unit 4
520 click building 3
900 clear
900 select unit 4
900 move 2006
# The harvester goes there with no money left.
1100 clear
1100 select unit 3
1100 click building 3
# A power plant is sold: repairs go on.
2000 clear
2000 sell building 1
# The harvester is sold on its bay, and then the bay itself.
3000 sell building 3
3050 sell building 3
# The personnel carrier is sold, and the bay is sold with the tank driving
# onto it.
3200 sell building 0
3250 select unit 0
3250 click building 0
3340 sell building 0
