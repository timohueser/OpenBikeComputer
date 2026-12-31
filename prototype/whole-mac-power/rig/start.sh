#!/bin/sh
# start.sh BUILD FLIGHT : opens the flight's place; the first load after a rebuild draws broken ground, so it loads twice and tests the ground
case $2 in look) Q="lat=46.6131&lon=7.9411&height=2450&mode=fly&heading=0&pitch=-4"; C="46.6131,7.9411";; *) Q="lat=46.8160&lon=8.3850&height=1350&mode=fly&heading=80&pitch=-12"; C="";; esac
for i in 1 2; do ./cmd.sh open "$1/trailview.html?$Q&date=2026-08-15&time=15:00" >/dev/null; ./cmd.sh run "await trailView.waitForIdle(); return JSON.stringify([await cliffs($C), trailView.stats().failed])"; done
