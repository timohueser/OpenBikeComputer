#!/bin/sh
# weigh3.sh FLIGHT ROUNDS : the variants in turn on one flight, appended to work/watts.jsonl
OUT=$PWD/../../work/watts.jsonl python3 ab.py ${S:-6} $1 "today|motion({})" "0.5|motion({scale:0.5})" "shows 2|motion({shows:2})" "both|motion({scale:0.5,shows:2})" "30 fps|motion({rate:30})" --rounds ${2:-1} --lap ${LAP:-40}
