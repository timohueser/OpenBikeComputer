#!/bin/sh
# cmd.sh PATH BODY : one command to the rig
curl -s -m ${T:-300} --data-binary "$2" http://127.0.0.1:${SERVE:-9541}/$1
