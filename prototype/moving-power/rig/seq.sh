#!/bin/sh
# seq.sh FLIGHT FROM "name|motion" … : frames 60 and 61 (and 62 with shows 3) of a flight for each variant, their finished pictures, and the comparison (PY: a Python with Pillow and NumPy)
F=$1; FROM=$2; shift 2; D=$PWD/../../work/seq; mkdir -p $D; KEEP=${KEEP:-60,61}
for v in "$@"; do n=${v%%|*}; ./cmd.sh frames "{\"dir\":\"$D\",\"as\":\"$F-$n\",\"name\":\"$F\",\"from\":$FROM,\"lap\":${LAP:-40},\"n\":${N:-61},\"keep\":[$KEEP],\"js\":\"${v#*|}\"}" >/dev/null; done
for k in $(echo $KEEP | tr , ' '); do [ -f $D/$F-true$k-rest.png ] && [ -z "$NEW" ] || ./cmd.sh frames "{\"dir\":\"$D\",\"as\":\"$F-true$k\",\"name\":\"$F\",\"from\":$(python3 -c "print($FROM+$k/60/${LAP:-40})"),\"n\":0,\"rest\":true,\"js\":\"motion({})\"}" >/dev/null; done
for k in $(echo $KEEP | tr , ' '); do (${PY:-python3} look.py $D $F-true$k-rest $(for v in "$@"; do echo $F-${v%%|*}-$k; done) > $D/look-$k) & done; wait; for k in $(echo $KEEP | tr , ' '); do cat $D/look-$k; rm $D/look-$k; done
