# Orders for BOARD.INI: soldiers boarding transports. See README.md.
# Three riflemen board the APC.
30 select infantry 0
30 select infantry 1
30 select infantry 2
30 click unit 0
# A rifleman and a grenadier board the transport helicopter, once it has
# landed again.
300 clear
300 select infantry 3
300 select infantry 4
300 click aircraft 0
# The APC drives east, and the helicopter flies south.
600 clear
600 select unit 0
600 move 1570
700 clear
700 select aircraft 0
700 move 2590
# The APC lets its passengers out, then the helicopter.
900 clear
900 select unit 0
900 click unit 0
1100 clear
1100 select aircraft 0
1100 click aircraft 0
