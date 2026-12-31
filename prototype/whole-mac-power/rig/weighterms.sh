#!/bin/sh
export OUT=$PWD/../../work/terms2.jsonl; rm -f $OUT
for f in ${F:-fly walk}; do python3 ab.py 2.5 $f "all|reuse(false);use()" "flat|use('flat')" "noroad|use('noroad')" "nonoise|use('nonoise')" "norock|use('norock')" "nowall|use('nowall')" "nosward|use('nosward')" "nopatch|use('nopatch')" "nosun|use('nosun')" "noair|use('noair')" "pieces ground flat|use('pflat')" "pieces flat|use('pout')" "all again|use()" --rounds 2 --lap 40 | grep "  = "; done
