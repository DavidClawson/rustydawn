# Orders for PRODUCE.INI. See README.md.
# A rifleman, a jeep and a power plant, all at once (one of each kind).
10 build infantry 0
10 build unit 8
10 build building 12
# The jeep is held, then goes on.
60 hold unit 8
90 build unit 8
# A grenadier can't start while the rifleman is being built.
100 build infantry 1
# The power plant, finished, can't go far from the base, then goes beside the other.
280 placing building 12
280 place building 12 1340
300 place building 12 1307
# A grenadier is started and given up.
400 build infantry 1
450 cancel infantry 1
# A second jeep, held twice and given up on hold.
460 build unit 8
500 hold unit 8
520 hold unit 8
540 cancel unit 8
