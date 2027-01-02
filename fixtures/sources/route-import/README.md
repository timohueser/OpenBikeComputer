# Captured route-import exports

Real GPX files from the route planners riders use. `firmware/obc-route/src/symbol.rs` maps a
planner's freeform `<sym>` or `<type>` text onto one of the place categories. That table is a
curation read off real exports, not a standard, so it is held by real exports and not by GPX
written for a test.

| File | Provenance | Licence |
| --- | --- | --- |
| `komoot-schwarzwald.gpx` | komoot export, `creator="https://www.komoot.de"`, "Schwarzwald Tour · Tag 2": 150 track points and five `<wpt>`. The symbols are Garmin names komoot copies through — `Flag, Blue` three times, `Restaurant`, and `Fishing Hot Spot Facility`, which no category fits. Who exported it is not recorded anywhere in the tree. | ODbL-1.0 for the track, which is komoot's routing output over OSM ways. **The authored part — the chosen route and the five waypoint names — is unconfirmed**, pending the owner. |
