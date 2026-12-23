# OSM source preparation

Run these commands from the repository root:

```sh
./tools/obc test -p obc-osm
./tools/obc exec cargo clippy -p obc-osm --all-targets -- -D warnings
```

Prepare Osmium on PATH, or set `OBC_OSMIUM` to its executable. The Osmium cases run when
that tool is present; they write their own tiny input. Each step records the Osmium version in
its metrics.
