# Orders for DRIVE.INI: vehicles driving. See README.md.
# The medium tank turns round and drives south, round the trees.
10 select unit 0
10 move 1685
# The jeep drives east, then is sent back west while still moving.
60 clear
60 select unit 1
60 move 1314
90 move 1298
# The mammoth tank drives a diagonal, and is stopped on the way.
150 clear
150 select unit 2
150 move 1830
190 stop
# The MCV turns and drives north-west.
250 clear
250 select unit 3
250 move 1126
# The medium tank comes back north, round the trees the other way.
400 clear
400 select unit 0
400 move 1173
