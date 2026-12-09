# Orders for WALK.INI: soldiers walking round a line of trees. See README.md.
# One rifleman walks round the trees; the flash marks where he's going.
10 select infantry 0
10 move 1685
# Two more go together: only the first answers, and they share the cell.
40 clear
40 select infantry 1
40 select infantry 2
40 move 1686
# The grenadier and Rambo are sent onto the power plant: no flash, and they
# stop next to it.
100 clear
100 select infantry 3
100 select infantry 4
100 move 1887
# The civilian sets off on a long walk and is stopped on the way.
160 clear
160 select infantry 5
160 move 2000
200 stop
# The first rifleman comes back to where he started.
300 clear
300 select infantry 0
300 move 1300
