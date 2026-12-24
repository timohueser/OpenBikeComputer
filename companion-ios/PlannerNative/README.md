# Native planner providers

The Companion app compiles the Swift files in this directory. `RouteProvider`
calls the planner-service static library through `PlannerNative.h`; keep that header
equal to the `#[no_mangle]` block of `planner/service/src/native.rs`.
`RoutingInstaller` installs the routing of the offline areas with the same library.
`PMTilesArchive` reads the tiles of a map pack in byte ranges, and `MapPacks` finds the pack of a
tile, in an installed map or in the online release. Follow
[the iOS on-ramp](../README.md) to build the app.

Run from the repository root to compare the PMTiles reader with the pinned
upstream writer:

```sh
bash companion-ios/PlannerNative/test-tiles.sh
```

## Companion download service

Use a planner release of `obc data`. Each planner release has
its own download service beside its routing and search services: `obc data serve`
starts them. The app calls `downloads` of the active release in the planner pointer.
Without it, the app calls `/planner-offline/`, which `obc data serve` answers with the
downloads service of the current release.

The VPS holds selection metadata; published payloads stream from R2. On the VPS,
`journalctl -u obc-data-serve` shows failures. The service evicts old
selection metadata within its cache budget. A phone can select an expired
area again. Installed maps remain usable.
