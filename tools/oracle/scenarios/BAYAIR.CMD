# Orders for BAYAIR.INI: helicopters and repair bays. See README.md.
# The Orca, home on its pad, and the transport each go to a bay.
300 select aircraft 0
300 click building 0
320 clear
320 select aircraft 1
320 click building 2
# The tank can't have the busy bay.
700 clear
700 select unit 0
700 click building 0
# The Orca flies off half repaired.
900 clear
900 select aircraft 0
900 move 1556
# The Orca and the tank are sent to the same bay. Only one can have it: the
# tank, the Orca having to take off first; that lands beside it.
1300 clear
1300 select aircraft 0
1300 select unit 0
1300 click building 0
# The transport is sold on its bay.
2600 sell building 2
# The Orca goes to the other bay.
3000 clear
3000 select aircraft 0
3000 click building 2
