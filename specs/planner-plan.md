# Editable planner files

An `.obcplan` file is a UTF-8 JSON object: one editable plan. It has no
browser database ID or database revision, and no routed line: the planner calculates the line again
from the points. Import gives the plan a new ID and does not replace another plan.

- Version: `version` is `1`.
- Writers: the web planner (`builder/web/src/lib/planner/library.ts`).
- Readers: the web planner; the companion app reads the [plan object](#plan-object)
  (`OBCDomain/PlannerPlan.swift`).

## Envelope

| Field | Value |
| --- | --- |
| `format` | `"openbikecomputer-plan"` |
| `version` | `1` |
| `name` | String with at least one non-whitespace character, at most 120 UTF-16 code units before trimming |
| `trip` | Plan object |

## Plan object

The web planner requires `points`, `routeOrder` and `days`. The companion app also requires
`budget`, `target` and `limit`. The web planner ignores these three fields on import, along with
`climbTarget` and `sleep`.

| Field | Value |
| --- | --- |
| `points` | Array of point objects |
| `routeOrder` | Array of point IDs in route order, as specified below |
| `days` | Integer from 1 to 64 |
| `daysSet` | Optional `true` for a fixed day count. Without it, the web planner can estimate the days of a multi-day trip. |
| `budget` | The web planner writes `"days"` |
| `target` | The web planner writes the value of `days` |
| `limit` | The web planner writes `0` |
| `mode` | Optional `route` or `trip` |
| `name` | Optional signed-route name |
| `bike` | Optional activity: `road`, `gravel`, `touring`, `mtb` or `hiking` |
| `preset` | Optional preset: `Balanced`, `Less climbing` (`touring`, `road` and `gravel` only), `More gravel` (`gravel` only), `Technical` (`mtb` only) or `Alpine` (`hiking` only). A reader uses `Balanced` for a preset that the activity does not have |
| `pace` | Optional pace of a ride: `easy`, `moderate`, `sporty` or `fast`. The web planner shows the times at `moderate` for a missing or unknown value |
| `startDate` | Optional valid calendar date in `YYYY-MM-DD` form |
| `loop` | Optional `true`; the start also ends the route |
| `splits` | Optional object from night numbers to progress from 0 to 1 |
| `stay` | Optional stay array: the kinds of place that the suggested nights look for. Without it, all four kinds apply. |
| `nightStay` | Optional object from night numbers to stay arrays: the kinds of place for that night only, instead of `stay` |

A stay array holds one or more strings, each at most one time: the kinds `camp`, `hut`, `hostel` and `hotel`.
A reader ignores a kind it does not know; with no known kind left, all four kinds apply.

A night number N, from 1 to `days - 1`, is the end of riding day N in `night-N`, `splits` and
`nightStay`.

Each point has a unique non-empty string `id`, a string `label`, and a two-number `coordinate` in
longitude/latitude order. Longitude is from -180 to 180. Latitude is from -90 to 90.

The point `kind` is `start`, `finish`, `pass`, `via`, `waypoint`, `night`, or `marker`.
Optional fields are boolean `autoLabel`, string `placeKind`, string `placeId` (the search id of the
mapped place that the point stands for, such as `n123`), string `locality` (the town of that place),
and `leg` (`routed`, `straight`, or `drawn`). A drawn leg can have a `drawn` array of coordinates
that can include its endpoints. A drawn coordinate can have a third finite number, the elevation in metres.
Optional `turnaround` is `true` when the point turns the route back. Any point can have an optional string `note`, such as
the description of a route file's waypoint.

A point can have a `stages` pair. Its entries are the official stage numbers of the signed trail
before and after that point, in riding order. Each is an integer from 1 to 2^53 − 1 or `null`.

A marker can have a string `legEnd`: the ID of the route point that ends the leg the marker belongs
to. In a loop, the start ends the closing leg. The route can pass a marker more than once. A pass at
most 100 m farther from the marker than the nearest pass is a near pass. The planner shows the
marker on the near pass whose leg is nearest, in route order, to the leg that ends at `legEnd`.
Without `legEnd`, or when no leg ends at it, the planner shows the marker on the nearest pass.

A night has integer `night` from 1 to `days - 1` and ID `night-N`, where `N` is that number. Night
numbers are unique. Markers do not count as route points. An open plan with two or more route points
has one start and one finish. An incomplete plan has zero route points or one endpoint, with optional
markers. A loop has at least two route points, one start, and no finish.

The route goes from the start through the points of `routeOrder` to the finish. A loop goes back to
its start. `routeOrder` contains each route point that is not the start or the finish one time.

## Import

Import validates the complete file before saving it. An invalid plan rejects the file.
The open plan stays unchanged.
