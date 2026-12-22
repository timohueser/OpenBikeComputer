# TrailView feature tiles

The archive of the layer `planner/trailview-features`: the OSM features that TrailView draws, with
their heights. The kind table [`data/trailview/kinds.json`](../data/trailview/kinds.json) selects
the features and the tags that the tiles keep.

- Version: `features_format` 6. The viewer also reads format 5, whose vertex words have the same layout
  with no deck sidewalk decisions or `landed` bits.
- Writers: the bake `host/obc-trailview-features`. Its step reads the OSM of `planner/osm` and the
  master terrain of `planner/terrain/grid` in the same release, and the water polygons of
  the source `water-polygons`.
- Readers: the TrailView engine (`builder/web/src/lib/trailview/stream/features.ts`), the ground
  plan (`host/obc-ground-plan/src/tile.rs`), `tools/planner_verify.py`.
- Test vectors: [`vectors/trailview-features.json`](vectors/trailview-features.json) and
  [`vectors/trailview-features.bin`](vectors/trailview-features.bin): one tile in its decoded form
  and its bytes. The encoder of the bake and the decoders of the readers read both.
- Related: [obc data layers](obc-data-layers.md#layers), [TrailView tiles](trailview-tiles.md).

## Archive

The archive is PMTiles v3 with tile type 0 (unknown), gzip tile compression and XYZ tile
addresses at zooms 8 to 13. The grid step packs the tiles in [map
packs](planner-offline.md#grid-publication-and-selection).

| Metadata | Value |
| --- | --- |
| `features_format` | 6 |
| `extent` | 16384: tile units across a tile |
| `buffer_m` | 40: the buffer on the ground, in metres |
| `attribution` | The credit of OpenStreetMap |
| `bounds` | West, south, east and north of the region |

Zoom 13 holds every active kind. Zooms 8 to 12 hold the kinds whose `min_zoom` is that zoom or
lower. A tile that meets `bounds` and that the archive does not hold has no features.

### Buffer

1. A tile holds each feature that comes within the buffer of the tile square, cut to the square
   grown by the buffer (the buffered square).
2. In tile units, the buffer is `buffer_m` on the ground at the tile edge nearer the pole.
3. The cut makes no vertex. A line piece keeps whole each segment that meets the buffered square,
   and more vertices past those segments at each end: 2 for a `river` or a `stream`, else 1.
4. A ring keeps whole each edge that crosses a side of the square, and joins the vertices outside
   the side directly. Such a join lies outside the square.
5. Inside the buffered square, the tiles that hold a feature hold the same vertices and edges.
6. A tile owns the points from 0 to less than 16384 on each axis. A reader that draws or places
   features uses only the part of a feature in that square.

### Generalization

1. Zoom 13 keeps each vertex, except on a way that the road solver aligns (see Alignment).
2. Below zoom 13, the bake simplifies each line and ring with Douglas-Peucker to `extent / 2048`
   tile units. A vertex repeated among the features selected for low zooms stays, and so do the
   ends of a line. Each edge of an area that crosses another edge of the same feature gets back
   the next Douglas-Peucker split point, until no two edges cross.
3. The bake simplifies a feature once for each zoom, before it cuts the feature into tiles.
4. Below zoom 13 the features have no alignment: a reader draws the chords.
5. After the cut, the bake rounds each vertex to tile units and removes consecutive duplicates. A line
   part with fewer than 2 vertices goes. A ring with fewer than 3 vertices or with no area goes;
   when an outer ring goes, its holes go too.

## Tile

A tile, after gzip decompression, is a sequence of varints and strings. A varint is an unsigned
LEB128 number. A signed value `n` is stored as the varint of its zigzag code: `2n` for `n ≥ 0`,
`−2n − 1` for `n < 0`.

```
tile    = varint string_count, string × string_count, varint feature_count,
          heads, tags, parts, vertices, along, tangent, grade, bank, words
string  = varint byte_length, UTF-8 bytes
heads   = (varint kind, varint header) per feature
tags    = (varint tag_count, (varint key, varint value) × tag_count) per feature
parts   = varint (vertex_count × 2 + outer) per part
vertices = (zigzag dx, zigzag dy, then varint z_code when has_z is 1) per vertex
along   = (varint 0 for a part with no alignment, or varint along_code) per part of a feature with
          has_plan 1
tangent, grade, bank = zigzag value per vertex of a part with an alignment
words   = varint word per vertex of a part with an alignment
header  = part_count × 16 + has_plan × 8 + has_z × 4 + geometry
```

Each stream holds one field in the order of the features, their parts and their vertices. A
stream has no length: the streams before it give its count.

`kind`, `key` and `value` are indices from 0 into the strings of the tile. The tags of a feature are
sorted by key. `geometry` is 0 for a point, 1 for a line and 2 for an area.

The features of a tile come in this order:

1. The kinds that no solver sets, in the order of the OSM file, the points and the lines before the
   areas.
2. The crosses, the buildings, the lifts, the water solver's features (rivers, streams, lakes,
   waterfalls, dams and dam points), the roads, paths and tracks, the bridge piers, the catenary
   masts, the platforms, the sea, the tunnel tubes and the tunnel ends.

The bytes of a tile do not depend on how much of the OSM file lies outside the region.

### Coordinates

Coordinates are Web Mercator tile units with the origin at the north-west corner of the tile, x
to the east and y to the south. The tile square is 0 to 16384 on both axes. A coordinate in the
buffer is below 0 or above 16384. For tile column `c` and row `r` at zoom `z`, a point with world
coordinates `wx`, `wy` in [0, 1] has `x = round(wx × 2^z × 16384) − 16384c` and
`y = round(wy × 2^z × 16384) − 16384r`. A feature with `has_plan` 1 counts in quarters of a tile
unit: `x = round(wx × 2^z × 65536) − 65536c`, and the same for `y`. A vertex that such a feature
shares with a river or a stream lies on a whole tile unit. Rounding takes an exact half to the
nearest even integer.

`dx` and `dy` are the difference from the vertex before, across the parts of the feature. The
first vertex of a feature is the difference from (0, 0).

### Parts

- A point has one part. Each vertex of the part is a point.
- A line part is a polyline of at least 2 vertices. A cut line has a part for each piece.
- An area part is a ring of at least 3 vertices. The ring does not repeat its first vertex.
  `outer` 1 starts a polygon, and the rings after it up to the next outer ring are its holes.
  The winding of a ring has no meaning. `outer` is 0 for points and lines.

### Heights

The solvers of the bake set the heights of a feature. A feature with no height has `has_z` 0.
With `has_z` 1, each vertex has a `z_code`. `z_code` 0 means not solved: the height is unknown,
never 0 m. Otherwise `z_code − 1` is the zigzag difference in centimetres from the last solved
height of the feature, which starts at 0. A height is in metres in the vertical datum of
`planner/terrain`.

#### Classes

- Each vertex of a `main-road`, `road`, `path`, `railway`, `tunnel` or `gallery` has the height of
  the road surface or of the rails, except a `via_ferrata`, which has none.
- The class table [`data/trailview/roads.json`](../data/trailview/roads.json) gives the rules per
  class, among them the steepest grade and a smoothing length. It lists the tracks first.
- A track is a way with a `railway` of `rail`, `narrow_gauge`, `light_rail` or `funicular` and no
  `highway`. The class of a track is its `railway`, or `rack` when it has a `rack` tag other than
  `no`. The class of another way is its `highway`.
- The options of the step hold, in the order of the table, the grade, smoothing length, half-width,
  shoulder, sidewalk width and margin, snap distance (`snap_m`), corner radius and alignment fields
  of each class. They also hold the half-width and shoulder caps of each finish in
  [`data/trailview/finishes.json`](../data/trailview/finishes.json) and the fields used by Levels.
- The carriageway half-width of a non-track way with a numeric `width` prefix is half that
  number, clamped to 0.4–15 m. Otherwise the half-width is `half_m` of its class, capped by
  `half_m` of its finish and by 15 m.
- The outer half-width of a way is its half-width plus the wider of its shoulder (`shoulder_m` of
  its class, at most that of its finish) and `sidewalk_m` of its class.
- The finish of a way is `Finish::of` of `host/obc-ground-plan/src/sections.rs`, with no town. The
  engine reads the same rules.
- A bridge is a way with a `bridge` tag other than `no`, `boardwalk` and `low_water_crossing`.

#### Ends of bridges

OSM often ends a bridge over the road that it crosses. Before the solve, the bake moves such an end on along the line
that goes on from it, so the deck spans the whole road:

1. The end line of a deck is as wide as its carriageway with the band `edge_band_m` of `plan.json` on both sides. The
   end moves where this line touches the outermost band of a way on the ground that the bridge crosses with no shared
   vertex.
2. One bridge holds the point. Every other way there is on the ground, ends there and goes on within 60° of straight
   on. The one of the first class, then the straightest, carries the line. It is of the bridge's class.
3. The end moves to the first place, in steps of 0.25 m, where the end line is clear of each way that the bridge or the
   line crosses, and from there on by the half-width of the way that goes on, as far as the end line stays clear.
4. The end moves at most 30 m, at most half the length of each way that goes on, and not as far as a vertex that
   another way holds. With no clear place before that, it stays.
5. The other ways at the point start at the new end.

A bridge that fails rule 2 lands on the way, and keeps its end. The bake's log gives the number of ends that moved.

#### At grade

Before the solve, the bake gives two ways that meet at grade with no shared vertex one vertex, the same point in
both. The rule mirrors the ground plan's snap (`graph::snap`). It reads the ways of the OSM file, those past the
region included, on the ground (no bridge, tunnel or indoor way, see Levels), of one `layer`:

1. Two ways that cross at `GRAZE_DEG` of the ground plan or more with no shared vertex both take the crossing
   point. Two tracks take none, and nor does a crossing within 10 m along either way of a vertex that a way off the
   ground holds: there the way goes over or under. A crossing within 1 cm of a vertex of either way is that vertex.
2. An end is the first or last vertex of a part of a road or path (not a track) that no other vertex of any way holds.
3. An end reaches the ways within 20 m (the graph's `SNAP_REACH_M`) along the ways from it, through their shared
   vertices, and the ways that those cross there (rule 1). It joins none of them.
4. Two ends of other ways within the lesser `snap_m` of their classes of each other, each the other's nearest: the
   lesser end (of the later class; of one class, the greater point) runs on to the better one.
5. Any other end within `snap_m` of its class of the carriageway of another road or path of its class or an earlier
   one, and within 20 m of its line, meets the nearest: the least distance past the edge, then the earlier class,
   then the lesser foot. It runs on to a vertex of that way within `snap_m` of its foot, else to the foot, which that
   way takes as a vertex; an end within 1 cm of the chord is the vertex itself.
6. No end runs on across another way of its `layer`.

The junction rules of the solver then give each such vertex one height (rule 6 of the Road solver). The metrics
count the crossings (`at_grade.crossings`), the ends of rule 4 (`at_grade.ends`) and of rule 5 (`at_grade.feet`), and
the bake's log lists the first 100 vertices with their rule and place.

#### Beside

Two segments of other ways are a pair where both lie on a bed (their four vertices have `level`, see Alignment), their
carriageways overlap, their ways are on one `layer`, and the two ways do not connect within 20 m along them through
shared vertices (`obc_ground_plan::beside`). The ground plan blends every pair but a rail's, where a platform stands.
After the solve, the bake runs the same test on its own vertices: a pair where an end of one segment beside the other lies more than `APART_M` (5 cm) off it
(with no end beside, the nearest ends), or reads an unknown height, loses the bits of its four vertices
(`beside_apart`).

#### Road solver

1. Samples: the master terrain every 2 m along each way.
2. Fit: a smooth height line to the samples, with weights that let a spike or a gully of the
   terrain go.
3. Ground: each vertex of a way lies within 5 m of the terrain across the way at each sample: of
   the range from the lowest to the highest terrain at the sample and at ± the half-width of the
   way, square to it. Past 5 m the bound gives way to the other limits. Past 8 m it gives way only
   to the pins of the approaches, the fords and the beds, which cost as much. A sample of a segment
   that ends where a bridge runs through has no bound. The end of a bridge that meets no way or a
   tunnel (a portal) stands on the terrain the same way.

   Over a pit the range reaches up to the pit's rims. Each side of a sample sees the samples along
   its stroke (see Alignment) within a descent of 8 m: a sample counts the highest terrain across its
   way less the descent along the ways to it, each at the grade of its class. Where the stroke ends
   at other ways, the side sees the lowest of what each way whose stroke runs through that point lets
   it see, or each way that leaves there where none runs through; a way without a grade is not
   passed. The top of the range is the lower of the two sides' highest, and at least the highest
   terrain at the sample. So the range grows only where the ways cross a pit whose sides rise faster
   than they can descend; a way without a grade has none of its own.

   The top at a vertex is the highest of the ways' that have a sample there and, at the end of a
   side road's approach (rule 6) or on a bed (rule 8), the leading road's at the foot, along each
   chain of such ends. Between two vertices the top is at least the straight line between theirs.
   So a way whose range is narrower never holds a vertex that it shares with another way, or a
   leader that it follows, lower than the other's range lets it lie.
4. Grade: each segment lies within the grade of its class on the line of OSM, with these
   exceptions:
   - The approach of a side road where the through roads give it its heights has no grade: on the
     surface of the through road, or on a link that is a side road at both of its junctions, past
     any junction where it runs through.
   - The fitted curve can pass the grade where the fit of the plan shortens the tip of a hairpin:
     the heights stay.
   - A tunnel between two portals holds the grade of its class, or 1:1 for a class without one,
     but never less than the terrain's rise from portal to portal over its length.
   - A side tunnel or a shaft that ends on another tunnel has the grade that its ends give it.
   - A tunnel that branches inside the mountain holds the grade only on its straightest line from
     portal to portal.
5. Ramps: a way of a class without a grade, where it leaves a road of a class with one or a bed, is
   a ramp for 15 m from the junction or the end of the bed, where no pin of the approach holds it:
   its grade differs from the terrain's under it by at most 25 %. The ramps are solved last, with
   every other height fixed. Over unknown terrain, a way has no ramp.
6. Junctions: ways that share a vertex have one height there. The first 4 m of a side road (1.5 m
   where paths meet) lie on the surface of the through road of a junction. These pins apply only
   to vertices at least 1 m nearer to that junction than to the next, and exclude side tunnels.
   The through road is the first class of the table at the junction; of two ways of that class,
   the pair that runs most nearly straight on.

   A side road or path on the ground extends the approach while its carriageway overlaps the outer
   band of a through arm on the same layer, including shoulders and sidewalks; of the two arms, the
   one it overlaps longer. The carriageway is the side's cross-section, and the band ends flat at
   the junction: a side square to the road leaves the band where its centre line does, and a side
   straight on from the end of a through road keeps its approach. The angle at the junction does not
   matter: OSM often draws a side's first metres across the road before it runs on beside it. At a
   fork of two paths the approach ends at separation. Where the through arm is a road, the
   side also extends the approach while the ground plan's corner round reaches it: a
   circle of the lesser `corner_radius_m` of their classes that touches the side's carriageway edge
   overlaps the arm's carriageway, within the first 20 m of the side, where the ground plan fits its
   rounds (`extent_m` of `plan.json`). The approach ends at the first gap, the next junction, the
   vertex before one that a bridge or a tunnel shares, the middle of a link that is a side road at
   its next junction too, or 30 m, where the bed rule takes over if applicable. The side takes the
   height at its foot on that arm. The end stays in the alignment. On leaving the overlap the grade
   limit applies, or the ramp of rule 5 runs from the end of the extended approach.
7. Beds: ways side by side lie on one bed (rule 8).

   A path tunnel may share a road tunnel's bed through a covered approach at **both** ends.
   From each path portal a single path gallery, short covered path link and road gallery must
   lead to the corresponding portal of the same road tunnel. Each pair of galleries and the
   tunnel pair run within 26° for at least 30 m end to end. Each vertex is within the two
   half-widths plus 2 m of the other line. The link and distance between portals fit that same
   reach. The path galleries lie on the valley side. A rail, split way, ambiguous connection or
   explicit path layer different from the road's excludes the match. If two path corridors
   claim the same road gallery, neither matches.

   For rule 8 only, each paired path takes its road's layer, including at the openings.
   On a gallery run led throughout by its own paired road, skip the terrain trend test. The slope
   there measures the cliff. Crossing order still uses the mapped layers.
8. A vertex of a way is beside the nearest way that meets each of these conditions:
   1. That way runs within 26° of the way, it is not of the way's stroke (see Alignment), and the
      foot of the vertex on it is not past an end of its stroke.
   2. The two share each opening that reaches either of them: the other has one between the same
      two states on the same `layer`s beside it, at most 10 m farther apart than the two ways.
   3. The two are in the same state and on the same `layer`, or each lies within 10 m of their
      shared opening between the two.
   4. It comes first: a class earlier in the table, or of one class a way earlier in the bake's
      order. It is the leader.
   5. No way in either way's group lies nearer on that side. The three groups are railway tracks,
      roads (including `highway=track`) and paths. A way whose stroke meets the vertex does not count.
   6. It is near: for a path beside a road or a `highway=track`, the edges of the two carriageways
      lie at most 2 m apart; a track lies within 6 m of a track; two other ways of one group have
      carriageways that overlap.

   An opening is an end of a way where a way in another state (on the ground, in a tunnel, on a
   bridge) runs on within 60° of straight on, or at any angle where no way in its own state runs
   on: a portal or the end of a bridge, not a tunnel or a bridge that leaves a way to the side. The
   reach of an opening on the ground runs from it along the stroke while the ground lasts, for the
   ramp length of the leader, whichever of the two has the opening: the length that the class of
   the leader needs to leave the terrain by 8 m at its grade, at least 10 m. It stops at the first
   vertex that lies in a pit of a way on the ground there: the rims (rule 3) of the terrain under
   that way's line rise more than 5 m over it, and they, not a ramp to the opening, hold the vertex.
   It still reaches 10 m. On a bridge or in a tunnel the reach is 10 m.

   On a run of such vertices along a way, d is the terrain under the way less the terrain under
   the foot, every 2 m on the ground, and d30 is the median of d over the 30 m around a vertex.
   - A vertex of two tracks where d30 lies more than 3 m from the median of d over the run is not
     beside.
   - A vertex of two roads or two paths where d30 lies more than 0.5 m from 0 is not beside.
   - A run where the line of least squares through d climbs by more than 5 % (3 % where most of
     the run lies beside a way of its own group), over 15 m of the ground or more, is not beside.

   Runs that meet where a way runs on into the next, as the strokes join, make a stretch. A
   stretch of 30 m or more that has a run on the ground is a bed. On a bed the way has the height
   of its leader at its foot and no forces of its own: no terrain sample, no ground bound, no grade
   and no smoothness between vertices of the bed, no line of its tunnel chain (a chain stops at
   each vertex of a bed), no approach, and no ford or cover that holds a vertex of the bed. A deck
   and a pass hold it, and through it its leader, but not on a segment with one end on the bed.
   Where a way leaves a bed, its first 15 m are a ramp (rule 5), also on the ways that it runs
   on into.
9. The solver ignores the terrain under a bridge and in a tunnel, and under a ledge between decks:
   a way on the ground of a class without a grade, shorter than 30 m (two ramps, rule 5), whose two
   ends each meet ends of bridges and no other way, that no way meets between them, and under most
   of whose samples the terrain falls across it more steeply than 1:1. No path lies on such a
   cliff, but on a ledge or a structure that the decks continue. In the solve of the heights it is a
   bridge whose two ends stand on the terrain (rule 3); the beds, the openings, the clearances, the
   passes and the sidewalks take it as a way on the ground. The grid of the terrain rounds off the
   edge of the gap under a bridge, so along the ways on the ground, the terrain within 8 m of the
   end of a bridge weighs a tenth: there a way runs on from farther back. It does so only where firm
   ground follows, a point at least 16 m from every bridge and tunnel and at most 32 m farther along.
   A tunnel keeps to a straight line between the two ends of its chain of tunnel ways that meet end
   to end. The line weighs less than the ground: the ground at a portal and the limits along the
   tunnel bend it. The line breaks at the
   vertex nearest to a way that the line alone passes too close under (rule 12), so a crossing near
   one portal does not move the other portal. A break keeps a distance from both ends: the length in
   which the class leaves the terrain by the 8 m of rule 3 at its grade. A class with a grade limit of
   25 % or more, or without one, has no break: the floor of an underpass is level under all of the
   ways over it. The line does not break at a vertex beside a junction of a side way, where no bend
   holds the grade, or on a chain with an end that meets no way. A way on the ground that
   meets a tunnel ends its chain there: a portal, on the ground. A tunnel chain with an end that
   meets no way runs level from its other end: a row as heavy as the line holds that end at the
   height of the other one. A bridge never sags under the straight line between the two ends of its
   chain of bridge ways.
10. Clearance: a bridge rises where it crosses water, or a road, a path or a track on the ground that
    it does not meet. Its road lies over the way below by at least the clearance plus a deck of 1 m,
    or 0.4 m for a path:

    | Below | Clearance |
    | --- | --- |
    | Water | 0.5 m |
    | Road | 4.5 m |
    | Path | 2.5 m |
    | Track | 6 m |

    Over a lake the clearance holds from shore to shore. Where the level of a waterway lies over the
    terrain at the crossing, the terrain is its level.

    The way below may sink to give the room. Over a way the room holds where the middle lines cross
    and where the bridge passes each edge of the way's carriageway: along the bridge by that way's
    half-width over the sine of their angle, at most 16 m and to the end of the bridge. A bridge whose
    end still lies on the road that it crosses after the ends have moved (Ends of bridges), within
    that road's outer half-width, meets it there and does not rise. One exception spans the road
    and its sidewalk together. Where the bridge clears a path held on the crossed road's bed and
    ends beyond the carriageway without meeting another way, it keeps the clearance over the
    road's middle too. That free end does not limit this crossing's rise under rule 11.
11. A bridge rises from where it lands at a height that it cannot move no more steeply than 1:1. An
    end that meets no other way or a tunnel stands on the terrain, and an end that leaves a
    junction as a side lies on the through road. A crossing that asks more lies where the bridge
    lands and does not raise it, and so does an edge that asks more from any end of the bridge.
12. A tunnel sinks where a road, a path or a track crosses over it without meeting it: the tunnel's
    road lies at least its bore + 1 m under that road's middle and both its edges, each on the
    segment of the tunnel under it. A road on the ground over a tunnel does not move.
    Where two tunnels cross, only the lower tunnel sinks, by the same rule at the crossing of
    their middle lines. Both must tag different `layer` values and no chain of tunnels sharing
    vertices may connect them. The lower segment must be on a graded line between portals
    (rule 4), wholly outside the distance from each end that rule 9 keeps straight. A class
    without a break keeps its line. Such a crossing does not make an underpass on the ground.
13. Passes: one way passes over the other where two bridges cross that no bridge joins or that both
    tag a different `layer`, and where two ways on the ground with a different `layer` cross,
    without meeting. The upper way is the one of the higher `layer`; at an equal layer, of the first
    class of the table; of one class, the later one in the OSM data. It lies over the other by the
    clearance and the deck of rule 10, a bridge at the edges of the other way too. Both ways may move
    to give the room. No way on the ground
    passes over or under a way on the ground of a negative `layer` without a `tunnel` tag.
14. Fords: these vertices lie 0.2 m below the water:
    - A vertex that a road or a path shares with a river or a stream, where each passes through it
      or meets another part of its own there. A culvert part that starts there makes no ford.
    - The crossing of a way tagged `ford` or `bridge=low_water_crossing` with a waterway.

    Only water near the terrain counts: water more than the largest `underground_m` of
    `waterways.json` under the terrain there is underground and has no ford, and water more than 8 m
    over it, such as a reservoir's level over its dry bed, would hold the way past its ground (rule
    3) and has none either. A road or a track gets these vertices only over water wider than
    `culvert_width_m`. Over narrower water it takes the culvert's cover of rule 15, tagged as a ford
    or not. A path tagged `ford=stepping_stones` is no ford and gets no such vertex:
    it keeps its height.
15. Covers: a road or a track on the ground that crosses a culvert lies at least `cover_m` of the
    waterway's kind in `data/trailview/waterways.json` over the water there. The water of a culvert
    lies on the straight line between the levels of the waterways at its two mouths, or at the level
    of the one mouth that has one. These have no cover:
    - a culvert with neither level;
    - a crossing whose water lies over the terrain there;
    - a crossing where the cover would lift the way by more than `cover_lift_max_m` of the kind
      over its height after the first solve.

    A path keeps its height. A road, a track or a railway on the ground, tagged as a ford or not,
    also gets a cover where it crosses a river or a stream no wider than `culvert_width_m` of its
    kind at 20° or more, unless a ford of that way lies within `(cover_m + 0.2 m) / grade` of its
    class, along the way. A way of a negative `layer` without a `tunnel` tag, and water tagged
    `bridge`, have no such crossing. Where one ends on the other, there is no crossing. A point that
    both pass through gives one crossing, whatever number of parts meet there. The rules of the
    water over the terrain and of `cover_lift_max_m` hold for these crossings too: where the lift
    would pass the most, the way keeps its height.

#### Solve

- The grades, the ground, the decks, the sags, the covers and the passes are limits.
- The solve seeks the minimum of the fit plus, per limit, a cost times the square of its distance
  past its band.
- Each scale stops after a round over the whole network whose quadratic model of the cost moves
  no vertex by 1 cm and in which no limit changes side, or when it reaches its round limit, 40
  rounds at the first scale and 150 at the final scale. Where the limits that act in that round
  are those that act at the minimum, the job lies within about 1 cm of it.
- Costs: the ground past 5 m costs the least, the other limits 100 times more, and the ground past
  8 m 100 times more again.
- A first solve without limits gives the weights of the fit, the culverts and the covers that
  hold. The ramps act after the rest.

#### Gate

- The bake fails when a vertex of a way on the ground lies more than 10 m past the terrain across
  its way, up to the top of the range of the ground bound that the solve gives it (rule 3; linear
  between the vertices of the solve). Not counted: a bridge, a tunnel, a vertex where a deck runs
  through it, a vertex on a bed, and a vertex that the solve gives no ground bound. The limit is the
  owner's. The message names the worst places.
- The metrics hold this census, and the same census of the rivers and streams, which does not fail
  the bake.
- The bake log and the metrics also count the places (one per position, where several ways share a
  vertex) more than 10 m off the terrain under their centre line. The gate does not.

#### Areas

1. The road solver works by area: an area is a tile of zoom 10.
2. The solve of an area holds each way within 500 m of the area, along the ways from the nearest
   vertex of OSM of a way in a straight line. A bridge or a tunnel has no length here: the solve
   holds it whole, and the ways that it crosses join at their distance from it in a straight line.
3. Each vertex of OSM in an area, and each vertex that the solver adds after it up to the next
   vertex of OSM, takes its height from the solve of that area.
4. A network of bridges and tunnels that share a point joins the solve whole, also where it runs
   past the region, with each way on the ground that meets one of its ends there.
5. In the order of the OSM data that the rules use, each way past the region comes after each way
   of the region.
6. The bake reads OSM to 20 km and one zoom-13 tile past the region. A network with an end past
   that which meets no way has no heights.
7. Whether a bridge is a culvert, and whether a tunnel passes under a road, is decided by the solve
   of the area of its first vertex.
8. A solve of an area does not depend on the other solves.

#### Culverts and shallow tunnels

- A culvert is a chain of waterway parts tagged `tunnel=culvert` or `tunnel=yes`, at most
  `culvert_max_m` of `data/trailview/waterways.json` (60 m) long. A chain runs on where exactly two
  of its parts meet end to end, and stops where open water has a level. A longer chain is a buried
  stream: it has no cover, and the roads over it keep their heights.
- A bridge shorter than 8 m whose deck lies no more than 1 m above the terrain after the first
  solve is a culvert, unless rule 10 raises it over a way. The tiles keep such a bridge without its
  `bridge` tag, as a road on the ground, and it holds the clearance of rule 10 over the water that
  it crosses.
- A tunnel whose terrain lies less than its bore (5 m, 2.6 m for a path, 6.5 m for a track) over it
  everywhere, and that rises nowhere more than 5 m over the terrain, is shallow: the tiles keep it
  as a way of its class, with its `tunnel` tag. A tunnel under a road, a path or a track stays a
  tunnel.
- The tiles leave out a part of a tunnel that rises more than 5 m over the terrain anywhere farther
  than 20 m from its ends, tested every 2 m. A shorter tunnel part, with no such sample, is left
  out where it rises more than 10 m over the terrain anywhere.

### Alignment

The road solver also fits the plan of each way that it sets the heights of. The fit runs in each
solve of an area, on the ways of that solve, and each vertex takes its alignment from the solve of
the area that gives it its height. Two areas agree to 2 cm and 0.5° where they meet.

Strokes:

- A stroke is a chain of ways that run on from each other. Where ways end at one point, two ends
  within 60° of straight on join: of the pairs, the one whose lower class comes first in the table,
  then the one that runs most nearly straight on. The two ways can differ in class, and another way
  can pass through the point.
- The two ways share the tangent at their join, and the sample there has the class of the two that
  comes first in the table.
- The fit does not depend on the direction of a stroke: the penalty on three steps takes the mean
  of the classes of its two middle samples.

The fit:

- It takes a sample of each stroke about every 2 m, and minimises the square of the distance to the
  line of OSM plus a penalty on the third difference of the samples.
- The smoothing length is 25 × `plan_tol_m` of the class table. The fit holds a sample harder while
  it leaves the line by more than `plan_tol_m`.
- These vertices do not move:
  - a junction, other than a point where only the two ways of a stroke meet,
  - a vertex of OSM of a bridge or a tunnel,
  - the end of the approach of a side road,
  - a vertex that a way shares with a river or a stream, and each vertex of a ford's crossing,
  - the vertices about a place where a clearance or a pass holds,
  - the two ends of a stroke.

A class with a `design_kmh` banks and widens in a bend of signed curvature `k`, from the fitted line:

- The bank is `V² |k| / 254`, at most `bank` of the class, to the inside of the bend.
- The widening is `widen_m` of the class in a radius of 10 m or less, and zero from 25 m, linear
  between.
- Both run in along the stroke: a triangle filter of ±22 m for the bank and ±12 m for the widening.
  Both are zero within 14 m of a bridge, a tunnel, or a junction with a road of its class or of a
  class before it, and reach their full value 18 m past that. A path or a track at a junction does
  not count.
- The widening moves the curve to the inside of the bend by half of it, but not within 14 m of a
  vertex that does not move. The rest is the field `widen`.

Kept vertices:

- The tiles keep the vertices that do not move, each end of a run of known heights, each vertex
  where `walk` changes (see Sidewalks), each vertex that has a `side`, each vertex with `level` next
  to one without, and the first vertex of OSM in each area along a way.
- After a kept vertex, the next one is the farthest point of the fit for which the curve below
  holds the fit and the solved heights within `keep_m` of the class table, with its tangents and
  grades as this format rounds them, and its chord holds the fit within 2 m and between its ends.
- Other vertices of OSM do not stay.

Between two vertices of a part, with the positions `p0`, `p1`, the unit tangents `t0`, `t1`, the
heights `z0`, `z1`, the grades `g0`, `g1` and the chord `c` in metres, the curve at `u` from 0 to 1
is the cubic Hermite curve

```
h00 = 2u³ − 3u² + 1,  h10 = u³ − 2u² + u,  h01 = −2u³ + 3u²,  h11 = u³ − u²
p   = h00 p0 + h10 c t0 + h01 p1 + h11 c t1
z   = h00 z0 + h10 c g0 + h01 z1 + h11 c g1
```

The fields follow the direction of the part:

| Field | Value |
| --- | --- |
| `along_code` | 1 + 2 × (decimetres along its stroke at the first vertex) + 1 when the metres fall along the part: it runs against its stroke. A stroke starts at 0 m at the end of the way that comes first in the bake's order of the chain. The metres are the length of the curve |
| `tangent` | The difference from the vertex before, 0 before the first vertex of a part, in 1/1024 of a turn from +x to +y, wrapped to −512 to 511. A reader takes the sum modulo 1024 |
| `grade` | The difference from the vertex before, 0 before the first vertex of a part, in 1/250. The rise per metre: from the solved heights, not fitted a second time |
| `bank` | In 1/1000. The rise per metre to the left of the direction |
| `word` | 16 × `widen` + 4 × `walk` + `side` + 2^20 × `level` + 2^21 × `landed` |
| `widen` | In centimetres. What the half-width of the road gains at the vertex |
| `walk` | The sides of the segment from the vertex on that have a sidewalk: 1 for the left of the direction, 2 for the right, 3 for both. At the last vertex of a part no segment starts: a reader ignores its `walk`, which the cut of a tile can leave set |
| `side` | The ways out of the vertex that leave its junction as a side: 1 for the way back along the part, 2 for the way on, 3 for both |
| `landed` | 1 at a ground path end placed on a deck sidewalk. Keep that end in place through snapping and corner rounding. A tile cut does not create a landing |
| `level` | 1 for a vertex of a way on the ground on a bed (Road solver, rules 7–8): of two neighbouring vertices of a follower's run whose heights lie within `APART_M` (5 cm) of their leader, both, and the leader's own vertices from the segment under the one's foot to the segment under the other's, on one leader way. A vertex that the way shares with another way is the way's own: a way that crosses a bed takes none. A segment whose two ends have it lies at grade with the way beside it, and the bake clears it at a pair of segments it did not level (Beside). The widening stays under 2^16 cm, so the bit lies over it |

The metres along run on through a stroke across tiles and ways.

`side`:

1. A way out is a way of a road or a track that leaves a point, toward its point 8 m along OSM. A
   path has `side` 0 and is never a way out.
2. Where three or more ways out leave a point, `side` marks each one but the through pair of the
   point.
3. Where only two ways out hold the first class of the table, their first OSM segments open by an
   angle of cosine −0.3 or less, and their points 8 m along lie at cosine 0.25 or more, they are the
   through pair (the apex of a hairpin).
4. Else, of the pairs whose points 8 m along open by an angle of cosine −0.3 or less, the through
   pair is the pair that holds the first class of the table, then the first class beside that, then
   that runs most nearly straight on.
5. A point with no such pair has no `side`. Where two ways out leave a point, both run through.
6. Where a track crosses three or more ways out of roads, the tracks and the roads each take this
   rule alone.
7. `side` serves the drawing only. The heights follow the through road of the solver (see Heights).
8. Below zoom 13 a tile has no `side`.

### Sidewalks

The bake decides `walk` in each solve of an area, along the samples of each stroke of the fit, for
each side of a way on the ground, a culvert included. A side can have a sidewalk where the class
table gives the class a `sidewalk_m` over 0 and the way is paved, is no ford and is no `gallery`.
A way is paved when it has no `surface` tag or one other than `gravel`, `compacted`,
`fine_gravel`, `pebblestone`, `dirt`, `ground`, `earth`, `mud`, `unpaved`, `sand`, `grass` and
`grass_paver`. On such a side:

1. OSM decides first. `sidewalk` `both` or `yes` gives both sides, `left` or `right` that side
   only, `no`, `none` and `separate` none. Then `sidewalk:both`, `sidewalk:left` and
   `sidewalk:right` set their sides: `yes` gives one, `no`, `none` and `separate` none.
2. A side without a tag has a sidewalk where 2 buildings stand within 25 m of the road's middle
   line, on either side of it. A building counts by the box of its outer ring.
3. A side has no sidewalk inside a bend whose radius is less than the road's edge, the
   sidewalk's width and `sidewalk_margin_m` of the class. The road's edge lies its half-width (see
   Heights) and its widening from its middle.
4. A side has no sidewalk where its middle lies on the footprint of another way on the ground or on
   the channel of a river or a stream: within that way's half-width and half the sidewalk's width.
   These do not count:
   - a way that meets the road, within 12 m of their junction;
   - a waterway's channel within 12 m of a vertex that it shares with a culvert part;
   - a waterway's channel where the water lies under a road or a track that crosses it on a culvert
     by the rule of Heights and holds its cover there: within the road's outer half-width, its
     widening and the channel's half-width, over the sine of their angle, along the water from the
     crossing.
5. A gap under 40 m along the stroke between two pieces closes, where no tag `no`, no way without
   a sidewalk and no bend of rule 3 lies in it. Rules 5 and 6 come after rule 4: the footprint of
   another way and a stretch without buildings do not stop them.
6. A piece that ends within 15 m of a junction, a point that three segments of ways or more leave,
   runs on to it, where no tag `no`, no way without a sidewalk and no bend of rule 3 lies between.
7. A piece that ends at a junction at one end and inside the stroke off a junction at the other,
   and is shorter than 15 m, goes.
8. A piece under 50 m goes, after rules 1 to 7 have decided every way of the solve. A piece is a
   run of sidewalk on one side that stops at both ends, followed across the vertices where it
   carries on into another line's sidewalk on the same side; its length is the sum over those
   lines. At a point, the ways out whose class has a `sidewalk_m` over 0 face corners in the order
   of their headings: the right side of one way out and the left side of the next face one corner,
   and a sidewalk on each carries the other on.

After the solve, a paved beam road on a bridge carries a sidewalk where the two ground
approaches of its class agree on the side and no span rules it out. Follow a split bridge end
to end, turning left and right with the direction of each way. The whole span takes the same
`walk`, including its ground ends. The tiles hold no `sidewalk` tags.

A separate `footway=sidewalk` bridge can describe that same sidewalk. Require the road to
declare it on that side, a single short straight concrete crossing on the same layer, unique
approaches on both banks and a unique match. The path must fit the walk width, overlap the
same kerb throughout, follow it within 15°, stay within 1 m of road height and end within
a road half-width of each end. The road then carries the walk in place of that path span.
The ground paths end 10 cm onto the walk at its middle, at the height of the banked kerb.
The `landed` bit keeps those ends in place.

### Structures

The bake adds these to the features of the road solver:

| Added | On | Value |
| --- | --- | --- |
| tag `deck` | each way of a bridge | The final slab depth in metres, the same at every zoom (see Levels) |
| tag `bridge:structure` | each way of a bridge that hangs | `simple-suspension`, where OSM does not tag a cable bridge: a path bridge longer than 40 m that runs more than 25 m over the terrain |
| tag `uphill` | each `gallery` | `left` or `right` of its way: the side where the terrain 10 m from it lies higher on average |
| tag `valley_m` | shared `gallery` (Road solver, rule 7) | on the road, metres to the outer edge of the path and its link, rounded up to centimetres. Zero on the path and link, which keep their surfaces under the road roof. Their finished curves must stay within the road's end caps and lateral reach, differing from its height by less than the slab drop of 0.15 m. The path stays on the valley side. The sill and posts remain beyond the path even where the uphill wall tapers to a narrower bridge |
| point `bridge-pier` | each pier of a bridge | Its height is the bridge's road there, on the curve of its deck (see Alignment). Its kind has the `min_zoom` of its bridge |
| tag `stations` | each `aerialway` with an end that has no station of its own | `start`, `end` or `none`: the ends that have one |
| point `catenary-mast` | each mast of the contact wire of a `railway` tagged `electrified` `contact_line` or `yes`, but not a funicular | Its height is its track's rail there. Tag `on` `deck` on a bridge |
| tag `levels` | each way of the road solver with a state (see below), at zoom 13 | `S` then `m K S` per end line: the state where the way's metres along begin, then per end line in rising metres its metres along, its kind (`A` a deck's end, `C` a closed end) and the state past it. A state is `D` on a deck, `O` on the ground, `H` not drawn |
| tag `storey` | each way of a deck that lies over another deck, at zoom 13 | Its storey over the ground, 2 or more. A deck without the tag lies on storey 1 |
| line `tunnel-tube` | each chord of the curve of a chain of tunnel ways with a part, at zoom 13 | Two vertices; the heights are the floor. See Tunnel parts |
| point `tunnel-end` | each head or seam, at zoom 13 | On the axis of the head's first hole or of the room before the seam. Its height is the floor there. See Tunnel parts |
| tag `parts` | each tunnel way of a room that draws, at zoom 13 | The parts of the two ends of its chain, as `ends` of a `tunnel-tube`: of the head that its opening enters |

#### Levels

1. The bake decides `levels`, `storey` and the depth of `deck` by the levels of the ground plan (`graph::levels`
   of `host/obc-ground-plan`, and `graph::level_tags` for the tags) with the rule tables of its own
   build. The options of the step hold the rule values that the levels read (`level_rows` of
   `kinds.rs`: the graph's fields of each class and waterway kind, `fill` and `reach` of each
   class, and the `structures` of `plan.json`). A change of the code of the levels takes a new
   revision.
2. The bake builds each zoom-16 cell of each zoom-13 tile that holds a way of the road solver as the
   viewer does: from the zoom-13 tiles of the bake and the terrain tiles of zooms 13 and 12 of the
   grid. Each cell decides the ways inside its square.
3. A way has a state where it is a bridge, or where it ends at the body of a way that it crosses.
   The way that ends is the smaller one, the later row of `roads.json`; of one row, the tunnel
   ends, and the crossing then gives no way a state (rule 4). A bridge there keeps its own state.
4. A tunnel way has no state: a tunnel is a way of the kind `tunnel`, or a way of a ground kind
   tagged `tunnel=yes` (the shallow tunnels of Heights). A reader ignores `levels` on a tunnel way.
5. The A lines of one deck group that cross or lie within `edge_band_m` of each other move in
   together: each A moves in along its way to where its centre line meets the line normal to their
   mean direction into the decks through the farthest one in. Each end line stays square to its own
   way. An A does not move onto or past a way that passes below its deck with room. One pass merges
   them; a cell merges the A lines that it sees.
6. The storey is one per deck group, the deck ways that share a point, joined over all cells: 1, and
   one more than each group under it at a crossing that a cell owns and whose ladder gives a deck
   (full or thin). A crossing of a group over itself lifts nothing.
7. The metres along of a way are those of its stroke (see Alignment): `along_code` at the first
   vertex of each part, and the length of the ground plan's curve of each span (`graph::curve`)
   from there, in the tile that owns the span.
8. Every zoom-13 copy of a way holds the lines of the whole way. Two lines at one metre come in the
   order A, closed. A number is the shortest decimal that gives the same 64-bit float.
9. The nominal deck depth is 1/30 of the longest span, limited to 0.5–2.5 m, or 1/40 within
   0.3–1 m for paths, rounded to decimetres. A hanging bridge takes the minimum. At a thin
   crossing the depth may use the upper class’s minimum plus the room above the ladder’s
   minimum. The smallest such allowance across the way caps the nominal depth. Keep the
   full precision of a binding cap for the deck, its piers and the clearance below it.
10. A way with a part that has no alignment has none of these tags.

#### Masts and platforms

- The masts of a track stand evenly along each of its ways, at most 50 m apart with a 1 cm
  tolerance on the way's length, 3 m beside its
  middle, or 2.5 m for a narrow gauge (`gauge` below 1200 mm, else `narrow_gauge` and `funicular`).
- On a bridge a mast stands against the deck's edge: 2.02 m beside the middle, or 1.62 m for a
  narrow gauge.
- A mast stands on the side away from another track that lies 1 to 8 m beside it. A track with such
  tracks on both sides has no masts.
- A mast on the ground that stands on a road, a path or water takes the other side of a track that
  has no such neighbour, where that side is clear. Else it moves along its track to the nearest
  clear place, on either side that it may take, in steps of 1 m, back before ahead, at most 25 m;
  else it goes. A mast on a bridge stays. Water is as for the piers; a road or a path is any way
  but a track and a tunnel, bridges included, within 1 m and its outer half-width.
- The bake leaves out a mast that lies less than 8 m from a mast before it. A track in a tunnel has
  no masts.
- Each vertex of a `platform` or a `platform-line` has the height of its top: 0.55 m, or 0.35 m for
  a narrow gauge, over the rail of the nearest track within 15 m that is not in a tunnel. A vertex
  with no track near takes the median of the other vertices. A platform with no track near has no
  heights.

#### Piers

- A bridge is the chain of bridge ways whose ends meet two by two. Its piers divide it evenly into
  spans of at most 45 m, or 30 m for a path.
- A pier that falls in water which the bridge crosses for less than 30 m moves 2 m past the nearer
  bank of it. A pier that falls on a road, a path or a tunnel moves 2 m past its nearer side. A pier
  that comes within 6 m of another pier or of an end goes.
- Water is a waterway within its half-width and 1 m, a river area or a lake. A road is its line
  within 1 m and its outer half-width (see Heights).
- A cable bridge has no piers.

#### Lifts

- Each vertex of an `aerialway` between its ends is a pylon. A way splits at each vertex where
  another `aerialway` ends: there is a mid-station.
- Where a span is longer than its rig allows, or where a carrier would come nearer the terrain than
  its clearance, the bake adds a pylon while the way has fewer than 200 vertices. It takes the
  middle of a long span. Otherwise it takes the point of least clearance among the 15 interior
  samples spaced at sixteenths of the span and at least 25 m from both ends. The rigs are those of
  `host/obc-trailview-features/src/lifts.rs`.
- An added pylon that stands on a road, a path or water (as for the masts) moves along its span to
  the nearest place off them, in steps of 1 m, back before ahead, at least 25 m from both ends; else
  the span takes no pylon.
- Each end point has one station, of the first way in the OSM data that ends there (tag
  `stations`). A `building` with an outer ring that holds an end or passes within 0.5 m of it is
  not in the tiles.

#### Walls and hedges

- A `wall` or `hedge` line is cut where it crosses the middle of a way on the ground (not a bridge,
  not a tunnel). From the crossing the cut grows in steps of 0.1 m, each way along the line, while
  the line stays within the way's outer half-width and each step leaves the middle by 1 cm at least.
  So a line that runs along a way inside its outline stays, as the widths are estimates, and loses
  only the stretch that crosses.
- A line is cut where it lies in the ring that a built tunnel part takes from the ground
  (`footprints` of `obc-trailview-parts`), sampled every 0.1 m.
- A closed line joins its first and last pieces where its first vertex is not cut. A piece shorter
  than 1 m goes, and a line with no piece left goes.

#### Buildings

A `building` in an area `landuse=industrial` or `landuse=farmyard` has the tag `landuse` of that
area: of the smallest such area that holds the mean of the vertices of its first outer ring. The
tiles do not hold these areas.

#### Waterways

1. Each vertex of a `river` or `stream` that is not in a tunnel has a water level, never higher
   than a vertex before it in its chain, or lies underground and has none (rule 5). The vertices run
   in the direction of the flow: the bake turns a way whose terrain rises by more than 5 m from end
   to end.
2. The width w of a waterway is its `width` tag where it is above 0, else `width_m` of its
   `waterway` value in `data/trailview/waterways.json`. Its half-width is w/2.
3. The level comes from the terrain at the waterway's own line, every 5 m: the highest level that
   never rises downstream within its chain and lies under the lowest terrain within ±(w/2 + 2 m)
   across the line and at least `freeboard_m` of the kind under the lower terrain at
   ±(w/2 + `bank_m`). The bound of a sample is the lower of these two limits there. Where the
   terrain is unknown, a sample takes the preceding level, or the first known level at the start of
   a run (rule 5). A run with no known levels has unknown heights.
4. Near a junction, within the bank top's distance of the widest waterway there, the bank tops lie
   in the other waterway's channel and do not count.
5. A pit on the line lowers the level there and after it, until the terrain falls under it. The
   waterways split into reaches at the points that they share. Reaches that meet one to one, at a
   point where no other water flows in or out, are one run. A chain starts at the start of a run,
   under the levels that flow into it (rule 6). Where its level would lie more than `underground_m`
   of the kind under the terrain at the sample's point on the curve of rule 8, where an added vertex
   would lie, the chain ends and the samples from there are underground: they have no level. Until
   then the level runs flat into higher ground. The crest of the underground stretch is the first
   sample of the highest bound after the stretch's first sample, before a bound falls
   `underground_m` under that highest one or the run ends. A new chain starts at the first sample
   past the crest whose terrain at the line lies no higher than at the sample before,
   `freeboard_m` under its bound, so that its head and banks cut a channel into the terrain, as a
   spring lies in one. At its bound its bank tops would stand on shoulders over a nose or a plain
   slope, and lie flush with the terrain in a shallow hollow. So a line over higher ground is
   underground from where it lies `underground_m` deep to past the crest. A run whose last sample
   is underground gives its junction no level.
6. Waterways that share a vertex are one network: a level never rises through a junction, and the
   waterways at a junction have one level there. In a loop of waterways, the waterways go from the
   highest start down, and one that flows back into a junction before it ends below that junction's
   level.
7. A point in a lake, or within 2 m of its shore, holds the lake's level, but not the points that a
   waterway starts with there. A waterway never goes under a lake that it flows into.
8. Between two vertices of the OSM way, the bake keeps the samples at each end of an underground
   stretch as vertices, so that no span with two levels crosses one, and adds vertices at samples
   until both drawn levels between the kept vertices lie within 0.2 m of the level of every sample.
   In each round, each span between two kept vertices where a drawn level lies more than 0.2 m off a
   sample keeps its farthest sample. An added vertex lies on the curve of its span that the ground plan draws through
   the vertices of the map, at the sample's share of the span along the chords of the map, taken as
   a share of the curve's length.
9. The drawn level is read on the curve that the ground plan draws through the kept vertices. A
   span of that curve of length L (metres along the curve) has at share t of its length the cubic
   Hermite of the levels z0, z1 and the grades g0, g1 of its vertices:
   z0·(2t³ − 3t² + 1) + L·g0·(t³ − 2t² + t) + z1·(3t² − 2t³) + L·g1·(t³ − t²). A reader without the
   ground plan draws the straight level z0 + t·(z1 − z0) at the same t.
10. The grade at a vertex is the harmonic mean of the grades of its two chords where they fall the
    same way, else 0, and at an end of the way or beside an unknown level its one chord's.
11. A sample reads the level at the point of that curve nearest to its own point.
12. The curve of a span is the cubic Hermite whose tangents are the bisectors of the unit chords at
    each vertex, and the chord at an end of the way. It is the chord where a vertex turns by more
    than `curve_turn_max_deg`, where the curve leaves the chord by more than `curve_off_max_m` of
    the kind in `data/trailview/waterways.json`, or where it folds back. A curve beside a chord takes
    that chord's direction at their shared vertex, and its tangents shorten until it leaves its
    chord by at most `curve_off_max_m`.
13. The bake works on the points and levels before the tiles round them to tile units and
    centimetres.
14. The rules of the ways at water (fords, clearances, covers, culverts) read the levels at the kept
    vertices and the straight line between them.

#### Lakes

- Each vertex of a `lake` has one level. It is the median of the terrain inside the lake when 80 %
  of that terrain lies within 0.3 m of it; else the 15th percentile of the terrain 2 m inside the
  shore.
- A pond (`water=pond`) takes the lowest terrain 2 m inside its shore. A reservoir
  (`water=reservoir` or `landuse=reservoir`) takes the median of the terrain on its outline.
- An `ele` tag within 1.5 m of the level wins.
- The water solver solves each network apart, with each lake whose bounding box comes within 120 m
  of the bounding box of one of its waterways, and each other lake alone. A lake near two networks
  joins them into one solve. The levels are those of one solve of all waterways and lakes.

### Tunnel parts

The bake selects a part for each opening of a tunnel and writes it as the kinds `tunnel-tube` and
`tunnel-end` (`parts` of `host/obc-trailview-features`). The rule values come from
`data/trailview/parts.json`, the option `parts` of the step: per group of road classes `look`,
`collar_max_m`, `wing_max_m`, `least_height_m`, `rock` and `bore`, and the values of `bake`.
The values below are those names. The bake's centimetre is 0.01 m.

Chains and openings:

1. A chain is a run of the ways of the kind `tunnel` that meet end to end: it goes on through each
   vertex where the ends of two such ways meet and no other such way has a vertex. A shallow tunnel
   belongs to no chain.
2. A chain end opens where no other way of the kind `tunnel` has a vertex at its end vertex; else
   that end has no opening.
3. The tube is the curve of the chain's ways (at most 10 m between vertices), joined. Its section is
   that of its widest way: `half` is the way's half-width with its widening and `margin_m`
   (`margin_narrow_m` where the bore is `narrow_bore_m` or less), `height` is its bore.
4. An opening lies at the end vertex of its way. Where the vertex holds two or more arms of other
   ways of the road solver (the end of a way is one arm, a vertex inside a way two), the opening
   moves in along the chain to the first whole metre where both ends of its frame line, `half` +
   `shell_m` to each side, lie farther from each other way's line than that way's outer half-width;
   at most `junction_shift_max_m`, half the chain and the length of its own way.
5. Where the two openings of a chain would meet, both stay at the ends of the chain (`shift` 0).
6. The ground plan builds the stretch from the vertex to the opening as a way on the ground
   (`graph::build_open`). The bake counts the ways whose front is not clear (`front`):
   `fronts_not_clear`, with places.
7. A head and the shells of its collars move out of each other room that draws where a move clears
   them (see Rooms). The rooms of the head's holes and those open to them through a seam's hole are
   its own. A room's space is its outline swept along its axis, `half` to each side, from its floor
   to its arch. Where a point of the head lies in another room's space by more than the bake's
   centimetre, the openings of the head move in along their ways by the least whole metres that
   clear it, within the limits of rule 4, and the rooms and the ladder are made again. A head that no
   metre clears stays and is counted (`heads_in_rooms`, with places). `openings_moved_out_of_rooms`
   and `farthest_move_out_of_rooms_m` count the moves.
8. The bake reads a head as the builder draws it:
   - its wall from `-recess_m` to `face_m` − `recess_m` across its frame line, `half` + `shell_m` (a
     rim: and `frame_m`) past its outer holes and its wing rows past that, from its foot to `face`
     (a rim: to each hole's frame);
   - per hole the shell of its collar, `half` + `shell_m` to each side of its room's axis, from the
     foot to `shell_m` over its crown, out to the builder's reach (`need` of `obc-trailview-parts`; a
     box meets the other end's part at the middle of its room);
   - its foot: the record's, or `foot_m` under the lowest floor of each hole's room out to that
     `need` (of a box, the whole room).

The measure:

1. The bake measures each opening on the ground of the ground plan: each cell that holds a point to
   read is built as the viewer builds it, with the tags of the levels and the stretches to the
   openings on the ground.
2. The ladder reads a first measure with the stretches of all openings. The numbers read the
   stretches that the device opens: of each opening of a room that draws. The openings near a
   stretch that the first measure opened otherwise are measured again.
3. Where that ground no longer fits the kind (no cover, or cover past the limit), the end takes its
   next kind, and a pair with such an end is no pair.
4. The cover at a metre in is the least ground over the centre line and both outer walls (`half` +
   `shell_m` across), less the floor. The metre is covered where the cover is at least `height` +
   `shell_m` + `cover_m`.

The ladder, the measure and the floor read each room (see Rooms) as one tube: its `half`, its
`height`, its length, and the family and the group of its widest lane. Each opening takes the first
kind of part that fits, by these rungs in order:

1. No part where a vertex of the chain has no height.
2. A room whose lanes' chains are all shorter than `underpass_max_m`, with a way or a track on top:
   `box` at its openings. Its height comes from the floor of the tube, as for every part. A short
   chain under a building only has no part.
3. An end that meets no way and is covered at its opening: `free`.
4. An end whose first covered metre lies within `collar_max_m`: `rock` for a group with `rock`
   covered within `rock_cover_max_m`; else `arch`.
5. Else `free`.

What draws is decided once, in the bake, by the rule of the builder (`built` of
`host/obc-trailview-parts`):

1. A room draws where each of its ends is a seam or an opening with a part, and where it is not
   taken out.
2. The rooms of one seam, and the rooms of one arm, draw together or not at all.
3. These rooms do not draw: a room whose seam holds no hole for a room behind it; a room whose arm
   has an opening in no room; a room whose line leaves the bake's region; a room behind a seam that
   is too short for its `clear`; a room whose cap finds no place a wall from its door (see Rooms).
4. Of two openings within `pair_max_m` and `pair_max_deg` (also the two ends of one room) whose
   rooms draw, that lie at one level (neither over the other, see Rooms) and less than two `shell_m`
   apart across, the narrower room does not draw, then the one with the higher id.
5. These rules repeat until no room leaves.
6. A room that does not draw writes no record, and its ways have no tag `parts`, but for a room
   alone (rule 7).
7. What the rooms cannot build draws as a tunnel of one way: the arms of a room that does not draw
   run beside no other, and the rooms are made again, until each room draws or is alone (the whole
   of one chain with no seam). A room alone draws by the same rule; the region does not take it
   out. A room alone that does not draw, and is not taken out, writes the records of a tunnel of
   one way where an end has a part: its chords and its ways' tag `parts` name `none` at the other
   end, so the builder builds neither them nor that part's head, and the head is in no link.

Openings on one frame line share one head, a hole per opening, of rooms that draw. These links join
openings:

- A pair: two ends of rung 4 of one family (rail or not) within `pair_max_m` and `pair_max_deg`,
  whose rooms lie two `shell_m` or more apart across, their axes `JOINT_MAX_M` or less apart
  across. The nearest pairs come first, each opening in one pair.
- Two openings of any kinds within `pair_max_m` and `pair_max_deg` whose rooms lie at one level and
  less than two `frame_m` and two `shell_m` apart across.

Read back:

1. `JOINT_MAX_M` (`parts`) is 29 m. `BUFFER_M` is 40 m.
2. The bake reads the records of rooms that draw back as the zoom-13 tiles of its region hold them,
   each tile with its buffer, with the builder's `read_back` of `host/obc-trailview-parts`: each
   record in the tile that owns its point, each chord in the tile that owns its first vertex.
3. The builder closes an end of a chord at the opening of a record that it builds, one whose holes
   it all finds, or where another chord meets it.
4. Where it does not find a hole, or an end of a chord does not close, the joint is made again: at a
   head, each such opening has a head of its own (`openings_apart`), and its room keeps its lanes;
   at a seam or inside a room of lanes, the arms of that room run beside no other.
5. A head of one hole and the inner vertices of a room alone are whole in each tile: its chords are
   shorter than `BUFFER_M`. `joints_not_whole` counts the records and chords that the written
   placement does not hold whole.

Heads:

- The openings that these links join lie on the frame line of their group's far opening (see
  Rooms): the others move in along their ways to it. Where a way does not reach that line within
  `pair_max_m`, half its chain and its own way, its pair breaks and each opening has a head of its
  own.
- A head has one `tunnel-end`, at its first hole from the right of the line. The kind of each hole
  gives its collar and its section. The head is a wall where one of them is `arch` or `box`, else a
  rim round each hole.
- The point of a `tunnel-end` lies on the axis of its first hole at its opening. The frame of a head
  runs from `half` + `shell_m` right of the axis of its first hole to `half` + `shell_m` left of the
  axis of its last.

The numbers, in metres over the floor of the opening unless named:

- `collar`: the metres to the first covered metre. For `box` it is at most half the chain. For
  `free` it is at most `free_max_m` and half the chain, and that limit where no metre is covered.
  Each hole has its own.
- `face`: the highest ground on the frame line plus `coping_m`, at least `height` + `shell_m` +
  `band_m` (for a wall `frame_m` + `coping_m` in its place, where that is more), at most `height` +
  `shell_m` + `face_over_crown_max_m`, and at most the underside of a deck over the frame line or
  its wing walls less `coping_m`. In a head of holes, the least is over the highest crown and the
  most over the lowest; where the least lies over the most, the least holds. A deck is over them
  where that lies over the floor: a way that goes on from the opening on a deck is not. Under a deck
  lower than the least, the section lowers to fit, down to each lane's least height. If any hole
  still needs more room, the head takes rims instead, with `free` in place of each `arch` or `box`.
- `left`, `right`: a row of wall tops, one per metre out from the outer edge of the frame, the
  ground plus `coping_m`, from `coping_m` up to `face`. A row ends before the first metre whose
  ground lies under the floor + `wing_ground_m`, or that comes within `wall_m` of another room or
  another head, or at `wing_max_m`, and has one value at least. `left` is to the left of the way
  into the tube.
- `foot`: the lowest ground under the frame, its wing walls and its collars, less `foot_m`. The
  floors count as ground there, so `foot` is at most −`foot_m`.

Checks, on the ground of the measure with the stretches that the device opens, of the rooms that
draw at openings in the bake's region (past it the ground has no ways). Each is counted with its ten
worst places; none takes a kind and none fails the bake:

1. The wall: `walls_over_the_limit` counts the heads whose wall the ground over the frame line
   needs higher than `face` before a deck lowers it, that is, where `face_over_crown_max_m` caps
   it.
2. The opening is clear: each ask reads three rows in front of the head wall, 0.05 m, 0.5 m and
   1 m out from its front face, each 0.5 m across. On each row the ground on the hole's axis lies
   at most 0.5 m over the floor, plus the fall of the way in from the opening (over its first
   2 m) times the row's metres out from the frame line; a way that rises in gets no allowance. A
   free end with a collar of 0 is closed and has no opening. `openings_not_clear` counts the holes
   that fail. The rows in front feed no other number.
3. The tube is under the ground: over the metres in from an opening that its ask measures, from the
   first vertex of its floor at the builder's reach (`need` of `obc-trailview-parts`) to the middle
   of its floor, the ground over the centre line lies over the crown and `shell_m`.
   `tubes_out_of_the_ground` counts the ends that fail. A box runs to the other end's part.

Lengths in the tags have at most two decimals in metres. On a seam, `across`, `half` and a door's
offset and half-width have up to three. Spaces separate row values. A row holds one value per lane
of a room from its right wall to its left, or per hole of a head from the right of its line.
A row of pairs holds `a b` per item, its values at the first and
the second vertex. A room of one lane writes no `off`, `edge` or `up`, and a head of one hole no
`across`, `up` or `kind`.

| Tag | On | Value |
| --- | --- | --- |
| `section` | both | `round`, or `box` for an underpass and for each room of a seam with one; a row on an end |
| `half`, `height` | both | The inside half-width and height: of a tube, of the room; `height` of a chord its room's height at each vertex, a pair (of a lone tube one value where both are the same); of an end, a row: of each hole's room, its height there (see The floor of a tube). A room of two lanes or more rounds both up to the centimetre |
| `look` | both | `concrete`, `masonry` or `rock`: of the group, `rock` for a head whose holes are all `rock` |
| `class`, `surface` | tube | A row per tag, giving each lane's class in `roads.json` and its surface. The tube omits `surface` if every lane lacks it, and uses `-` for a missing value in a mixed row |
| `road` | tube | A row: the half-width of each lane's carriageway |
| `along` | tube | A row: the metres along the stroke of each lane's way at the first vertex, negative where the way runs against the chord |
| `off` | tube | A row of pairs: the metres to the left of the chord to each lane's axis |
| `up` | tube | A row of pairs: each lane's floor over the chord's floor; absent where all are 0 |
| `edge` | tube | A row of pairs: per two lanes the metres to the left of the chord to the edge between them |
| `ends` | tube | The parts of the room's two ends, the end behind the first vertex first: `arch`, `rock`, `box`, `free`, `seam`, or `none` for an end with no part of its own |
| `part` | end | `arch`, `rock`, `box` or `free`: of the first hole; `seam` for a seam |
| `heading` | end | Radians from x to y of world coordinates, three decimals: square to the frame line, into the tube of its group's far opening; of a seam, from the room before the line into those behind it |
| `collar` | end | A row: the collar of each hole; of `free`, the length of its shell |
| `across`, `up` | end | A row: each hole's metres to the left of the point, and its floor over the point's floor |
| `kind` | end | A row: the part of each hole |
| `face`, `left`, `right` | end | Where the head is a wall: not on `free`, nor on a head of rims |
| `foot` | end | The bottom of the head relative to its floor |
| `way` | end | A row of the ways that enter the head, from the right: the end vertex of each, `x y` in the frame of the ground plan (2^34 units per side): the point that each zoom-13 tile holds, a quarter unit times 32, or a whole unit times 128 on a way with no alignment |
| `shift` | end | A row: per way the metres along it from `way` to the line; 0 where it did not move |
| `front` | end | A row: per way 1 where its hole's front is clear, else 0: no way that lies over the room there (its surface over the hole's floor plus `height`) has its core on the frame line within `half` + `frame_m` of the hole's axis; a deck and a tunnel way do not count. The ground plan builds the approach of a clear front only |
| `door` | seam | Per lane of the room before the line that ends on it: its door's metres to the left of the point, half-width, floor over the point's and the bore of its way, four values per door |

Seams:

- A seam has the tags `part`, `heading`, `half`, `height`, `across` and `up`, plus `door` where a lane ends on the line.
- Its point lies on the axis of the room before the line, at that room's end; its height is that
  room's floor there.
- Its first hole is that room: `across` and `up` 0, the room's `half` and its height there. Each
  other hole is a room behind the line, from the right (see Rooms): its first vertex is the hole's
  point as the record gives it, and its first chord tapers from the hole's `half` to its own.
- A seam of one hole is a cap: the room ends there in the hill, and the builder draws the seam's
  face dark, as a closed end. The builder draws a door dark, up to the spring of the room before
  the line.

Tubes:

- Each `tunnel-tube` has the two vertices of one chord of the room from end to end (an opening or a
  seam), in the rising metres along the stroke of its base lane's way.
- A room end with no opening and no seam holds its end vertex.
- The two chords at a vertex write the same values for it.
- A tube of one lane at a seam has a vertex between its ends, in the middle of its metres outside
  the `clear` of each end (`vertex_gap_m` at an end with none).
- The viewer reads both kinds to build the tunnel parts. The heights of a tunnel way do not change
  with the parts.
- At a clear front the ground plan builds one forecourt per room. Its carriageway and core span
  the lanes' jambs plus `frame_m` on either side, then taper beyond the front of the head wall.
  At an obstructed front the way widens its shoulder and the layers outside it to the farther
  jamb of its lane. It narrows back to its own width over `approach_m` of `design` in
  `data/trailview/parts.json`, or over the way where it is shorter.

#### Rooms

Definitions:

- Two tunnel ways whose spaces come nearer than a wall are one room for as long as they lie beside
  each other.
- An arm is a chain that opens at both ends, has a height at each vertex and does not fold. Another
  chain is in no run and no head.
- A chain folds where its axis comes within its width and `wall_m` of itself, at metres more than
  twice that apart along it, and does not lie over itself there by its `height`, `shell_m` and
  `slab_m`. A chain that folds is alone.
- An arm's space at a metre is `half` to each side of its axis, and from its height to that plus
  `height`.
- Two spaces lie apart where the gap (the distance of the axes less the two halves) is at least
  `wall_m`, two `shell_m`, or one lies over the other by its `height`, `shell_m` and `slab_m`, each
  less the bake's centimetre.

The bake samples each arm at equal intervals of at most 1 m from opening to opening against the
axes of the other arms near it, with the heights of the road solver. At a metre another arm is,
tested in this order:

1. open: its foot lies past its openings;
2. apart: the gap is `wall_m` or more, less 0.01 m;
3. over: the one lies over the other by the lower one's `least_height_m` and `roof_m` (`shell_m` +
   `slab_m`) or more;
4. with: the two axes lead one way, or against each other, within `pair_max_deg`;
5. across: else.

Runs, lanes and rooms:

1. A run is a stretch of metres with each other, as both arms' own metres see it: at a corner of one
   arm the other's foot stays at the corner. Holes shorter than `room_join_m` close. A run shorter
   than `vertex_gap_m` is a crossing.
2. A run ends where an arm opens: at the openings of both arms on that side, on a frame line. Else
   it ends in the hill at its last metre, with a seam.
3. Where the next metres are across, of the two arms the narrower (then the higher id) turns away:
   its lane ends on the seam's line with a door, and its arm is in no room until the first metre
   `vertex_gap_m` or more past the line where it is with or across no arm (`lanes_in_a_wall`).
   There its room starts with a cap. The cap moves on along the arm a metre at a time until its face
   lies a wall from the room before the door, as the builder draws that room's chord at the seam
   (see below). A room with no such metre does not draw.
4. A stretch of metres over or across that no run holds, as either arm's metres read it, is over and
   under: by height where its metres are all over, else by the floor (they cross; where the two arms
   read it apart, they cross). Next to a run only a stretch with metres over counts, by height.
5. Each arm is cut where a run ends in the hill and where a lane that turned away is a room again. A
   cut inside a run cuts the other arm at its foot, until no cut is new. A cut within
   `vertex_gap_m` of another is that cut. The stretches between the cuts are lanes, and the lanes
   that a run joins are one room.
6. The base of a room is its widest lane, then the lowest id. Its centre line runs in the middle
   between the outermost edges of its lanes: on the line at each end, and at each vertex of the base
   and the foot of each vertex of another lane, its vertices `vertex_gap_m` apart at least.
7. At a vertex each lane has a place on the ring's line: the metres from the centre line to its
   axis, and its half-width along the line (its half over the cosine of its turn, at most
   `mitre_max`).
8. A lane of a narrow bore (`narrow_bore_m` or less) in a room with a wider lane lies at the side of
   the nearest wider lane, edge to edge, with its way's half-width and no margin. Narrow lanes on one
   side lie side by side outward, the nearest first.
9. `half` of the room is the largest place and half-width. The edge between two lanes lies in the
   middle between the left edge of the one and the right edge of the next.
10. The lanes of a room that open at one end open on one frame line: the line of the far opening,
    the one that no other opening of the room lies past by more than 0.2 m, then the farthest in. The
    others move in along their ways, within half their chain and their own way. A lane whose way
    does not reach the line is counted (`lanes_off_the_line`).
11. Where one side of the cuts of one place is one room, that place is a seam: a line square to that
    room's base through its cut, with a heading from that room (the room before the line) into the
    others. The lanes of all its rooms end on the line. A place with no such room is counted, and its
    rooms end with no part.

A seam is written from the row of the room before it: per lane its place, its half-width along the
line and its floor.

1. A hole per room behind the line runs from the right side of its first lane to the left side of
   its last, a door over a lane that ends on the line. A side between two lanes lies in the middle
   between them.
2. Each hole is cut back by `shell_m` from a side that it shares with another. The outer side of an
   outer lane lies at the room's wall.
3. A side lies on a whole centimetre, so `across` and `half` of a hole or a door are whole
   millimetres, as each position on the line is.
4. A room behind the line starts at its hole's point as the record gives it, with the places of the
   row kept inside the hole.
5. No vertex of a room behind the line but its other end lies nearer to the hole than `clear`, the
   largest of: its metres sideways from its own line over the sine of `pair_max_deg`; its `half`
   times the tangent of `pair_max_deg`; and `vertex_gap_m`. A join of two ways nearer than that is no
   vertex either.
6. A room behind a seam that is shorter than the `clear` of its two ends together (`vertex_gap_m` at
   an end with none) holds no vertex outside them: it does not draw.
7. The room before the line is as wide as its own lanes.
8. A seam whose row holds no hole for a room behind it, or whose rooms are not side by side in the
   row, is not whole.

A group of openings that links join (see the rungs) has the frame line of its far opening: one whose
line no opening of the group within `pair_max_m` and `pair_max_deg` of it lies past by more than
0.2 m, the one with the most such openings, then the farthest in along the group's way. Those
openings move in onto the line along their ways and take its heading. One whose way does not reach
the line, or that lies past it, stays. The others of the group, with each that stays, form the next
group.

The bake counts, on the final floors, halves and heights as the builder draws them, each two rooms
that draw and still come nearer than a wall and do not lie apart, read every metre and at each
vertex from both rooms (`rooms_that_touch`, with places). For this count:

- Past a room's end its space ends at the face across that end.
- A room's chord at a seam runs from its outline on the line (its hole, or of the room before the
  line its own `half`) to its ring at the next vertex, the edges straight, as the builder draws it.
- Past an end and on such a chord the gap runs between the two sections.
- A room before a seam and a room behind it are open to each other through the hole: of the two,
  only the part of a section on the other's side of the line counts.

#### The floor of a tube

Between its openings, the floor of a tube touches no other way. The bake lowers it so that the shell
of the crown lies under each way on top. The heights of a `tunnel-tube` are this floor, and the `z`
of a `tunnel-end` is the floor of its first hole there. The bake sets the floor before the numbers
of the openings.

Order:

- The rule runs once per arm from opening to opening, at the vertices of each room that the arm runs
  in, under the ways on top of that room read over its `half`, with the arm's heights, grade and
  least height. A vertex of two rooms (on a seam's line) runs once, under the ways of both.
- The bake solves the arms from the highest down: an arm after each arm of each room over a room that
  it runs in, and a room's floor with its last arm's.

Rooms of lanes:

- A room's floor at a vertex is its lowest lane's, and a lane's `up` its floor over that.
- A room of lanes is as high at a vertex as the least that holds the outline of each lane on its
  floor there, read at the corners of the room's outline as the builder draws it (a box section: the
  highest lane's top), and whose spring lies `kerb_m` or more over the floor of the lane at each
  wall.
- Where the shell of its crown would rise over a way on top, every lane there is lower by as much,
  each to its least height, and the room is as high as the ways on top let it be, at least as high as
  its lowered lanes need.
- At a seam's line it is as high as the rooms behind it need, each read at the corners of its outline
  as the builder draws it (`arch_segments` per lane), at its floor and its height as the records give
  them.
- A chord takes the height of each of its vertices: its roof follows the floor.
- A room over another in a stretch of over and under is a way on top of it, its underside its floor
  less `slab_m`: by height it makes only the section of the room under lower, by the floor the floor
  too.

The rules:

1. Reads: the curve of a way with heights, not of the kind `gallery`, is read on each chord of the
   tube that its reach (its outer half-width + `half` + `shell_m`) overlaps, at its nearest points to
   the points of the chord where its underside over the chord can bend: the ends of the overlap, and
   where the nearest point of a segment of its curve is an end of that segment or, of a room over
   this one, a vertex of that room's floor. A room over this one is also read from its own points,
   at their feet on the chord, as two rooms meet: the ends of its segments, the vertices of its
   floor, and where the chord's normal at an end of the overlap meets a segment. Between these points
   the underside and the floor are both linear along the chord. A vertex at such a point reads the
   way there. A point inside the chord caps both vertices of the chord, unless both vertices read the
   way and its underside there lies at or over the line between theirs.
2. A read counts where the foot of its point on the whole chain, extended past an end with an
   opening along its end chord, lies between the openings, each grown by the way's outer half-width.
   At a seam the foot stays on the line: a way over the room before it lies over the room behind it
   too.
3. The way lies on top where its height at that point is more than the at-grade band over the road
   solver's height of the chain at the foot (the lesser `snap_height_m` of the two classes, as at a
   crossing of the ground plan). A way that goes on from the chain's end meets it at the chain's
   height: it lies at grade. Its underside is its height less its `deck` on a bridge, else less
   `slab_m`.
4. Vertices: the tube gets a vertex where it enters and leaves the reach of each way within reach
   that is not of the kind `tunnel`, at grade or not. Its vertices lie at least `vertex_gap_m` apart:
   the openings and the joins of its ways stay, and a point of the curve nearer than that to a vertex
   is that vertex. An end of a reach nearer than that to a vertex inside the reach lies that far past
   the vertex, out of the reach; nearer than that to another vertex, it is none. Behind a seam no
   vertex lies nearer to the hole than `clear` (see Rooms).
   On the tile grid the two rings of a chord do not cross as far out as its faces draw: to the
   outside of the shell along the part of an end, else to `half`. Where they cross, the two vertices
   become one between them, nearer to the sharper bend. The openings, the seams and the joins of the
   ways stay: next to one of them the other vertex goes, and between two of them the neighbour that
   sets the sharper bend, if it can. A vertex that goes lies within `half` of the new line. Where no
   vertex can go, the vertices stay and the chord is counted (`folded_chords`).
5. Rise: a chord may rise by the `grade` of the class of the widest way (`grade_default` for a class
   with none) times its length, or by the rise of the road solver's chord there, the larger.
6. Cap: the cap at a vertex is the least underside of the ways on top there, less `shell_m` and
   `height`. The floor is the highest profile that is at most the road solver's height and the cap,
   and that keeps the rise of each chord. Then the floor rises where the rise from an opening needs
   it: the two ends keep their heights.
7. Height: where the floor lies over the cap, the inside height there is `height` less that
   difference, at least `least_height_m` of the group. A chord takes the height of each of its two
   vertices, and an opening takes the height at its vertex. The roof between the two is a line. At
   each read on the chord of a way on top or a room beside, the roof lies under the underside less
   `shell_m`: where one vertex is at its least height and the line rises over that, the other vertex
   is lower by what the line needs, to its least height. A room of lanes holds its roof by its lanes.
8. Clashes: the bake counts a clash, once per way, where a way lies over the floor (past an opening,
   the chain) by more than the at-grade band and the shell of the crown lies over its underside: the
   metres of the crown's top over the underside, not the depth of a cut beside the tube. It reads
   each chord at these points, with the chord's height as the builder draws it. The count holds the
   ways on top that the floor could not clear, and a way that was at grade with the road solver's
   height where the floor went down under it. Another way of the
   kind `tunnel` lowers the floor only as a room over this one; its clashes are counted apart, as
   tube clashes.

### Summit crosses

- A `cross` within 50 m of a `peak` takes the tag `summit:cross` `yes`.
- A peak with a `name` and with no cross within 50 m gets a `cross` with that tag alone at its node,
  except a peak tagged `summit:cross` `no`.
- The crosses come in the order of the file, then the added crosses in the order of their peaks.
- A peak is no feature of the tiles. A peak tagged `summit:cross` `yes` is a `cross`, the first entry
  that matches it.

### Sea

The bake adds the kind `sea`, `min_zoom` 8: each polygon of the source `water-polygons`
(`water-polygons-split-3857.zip` of osmdata.openstreetmap.de) whose bounding box comes within one
zoom-8 tile of the region. It is one area with its islands as holes, and each of its vertices has
the height 0 m, sea level in the vertical datum of `planner/terrain`. The polygons overlap by 100 m
at the split lines of the source.

## Kind table

The table is a JSON list of entries. An OSM object goes to the first entry that has its geometry
and a selector that matches its tags. An object that no entry takes is not in the tiles.

| Field | Value |
| --- | --- |
| `kind` | The unique name in lowercase kebab-case. For a kind drawn by an engine module, the module is `builder/web/src/lib/trailview/kinds/KIND.ts` |
| `geometry` | `point`: a node. `line`: a way, open or closed. `area`: a closed way, or a multipolygon relation with its holes. A closed way with `area=yes` is an area only, and one with `area=no` is a line only. Another closed way is a line and an area, and can give one feature of each, except when one tag selects it for a line entry and for an area entry: then it is an area only, as a closed `waterway=dam` is |
| `match` | A list of selectors. One selector must match. A selector maps OSM keys to `"*"`, any value other than `no`, or to a list of values. Each key of the selector must match |
| `keep` | The OSM keys whose values the tiles keep, when the object has them |
| `height` | `surface`: it stands on the drawn surface and has no height of its own. `pad`: one height for the whole feature, such as a house floor or a lake level. `profile`: a height for each vertex, such as a road or a river level. `none`: no height, such as an outline |
| `min_zoom` | 8 to 13, 13 when absent: the lowest zoom that holds the kind |
| `active` | `false`: the entry takes its objects and the bake drops them. `true` when absent |

- The bake validates the table before it reads OSM, and a test of `host/obc-trailview-features`
  validates the committed table.
- The readers need these kept keys: `sac_scale` and `surface` of a `path` (the look of steps),
  `service` of a `road` (a driveway), and `lit` of a `main-road`, a `road` and a `path`.
- A kind needs no engine module: `street-lamp` and `level-crossing` are for the ground plan's
  placement, and a `peak` only places summit crosses.
- The table is part of the options of the step.
