#!/bin/sh
# views.sh BUILD : saves the resting picture of each view
D=$PWD/../../work/cmp; ./start.sh $1 fly; i=0
while read -r mode h lat lon head pitch; do ./cmd.sh run "trailView.view = { ...trailView.view, mode: '$mode', height: $h, lat: $lat, lon: $lon, heading: $head, pitch: $pitch }; await trailView.waitForIdle(); await sleep(200); return 1" >/dev/null; ./cmd.sh shot $D/$1-$i.png >/dev/null; i=$((i+1)); done <<V
fly 1080 46.8203 8.4031 165 -20
fly 1090 46.8215 8.4000 200 -25
fly 1080 46.8190 8.4080 260 -20
fly 1070 46.8175 8.4010 30 -18
fly 1060 46.8160 8.3950 60 -12
fly 1120 46.8225 8.4070 180 -35
fly 1100 46.8170 8.4100 300 -25
fly 1090 46.8150 8.4060 340 -22
fly 1350 46.8160 8.3850 80 -12
walk 1.6 46.8195 8.4030 200 0
walk 1.6 46.8210 8.4015 120 0
walk 1.6 46.8180 8.4050 280 0
walk 1.6 46.8165 8.3925 60 -4
walk 1.6 46.8150 8.3890 75 0
V
