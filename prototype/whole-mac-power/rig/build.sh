#!/bin/sh
# build.sh [NAME] : builds the page of this checkout into prototype/work/builds/NAME
cd "$(dirname "$0")/../.." || exit 1
B=$PWD/work/builds/${1:-new}; mkdir -p work/builds
cd ../builder/web && NODE_OPTIONS=--no-experimental-webstorage npm run -s build:trailview 2>&1 | grep -i "error\|built in"
rm -rf "$B" && cp -Rc dist/trailview "$B"
