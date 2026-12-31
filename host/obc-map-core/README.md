# Shared map types and bytes

Run these commands from the repository root:

```sh
./tools/obc test -p obc-map-core
./tools/obc exec cargo clippy -p obc-map-core --all-targets -- -D warnings
```

Generate the checked config schema with:

```sh
./tools/obc exec cargo run -p obc-bake --bin obc-pack -- schema --config > host/obc-map-core/schema/config.schema.json
```
