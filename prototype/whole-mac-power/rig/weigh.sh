#!/bin/sh
# weigh.sh FLIGHT : watts of a frame that draws only the resolve and one more part
V='variant({scale:0.7});'
OUT=$PWD/../../work/weigh.jsonl python3 ab.py 4 $1 "nothing|$V only()" "ground|$V only('ground')" "ground, 0.5|variant({scale:0.5});only('ground')" "plants|$V only('plants','place')" "under|$V only('under')" "place|$V only('place')" --rounds 1
