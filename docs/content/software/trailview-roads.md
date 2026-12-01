---
title: How TrailView draws roads and water
description: Why TrailView builds one ground plan of the roads and the water near the eye, and which parts of the view read it.
---

# How TrailView draws roads and water

TrailView draws the roads, paths, railways and water near the eye from one ground plan. The plan is a
map of faces in two dimensions, then their heights, then a mesh. The mesh near the eye, and the paint
and the shape of the terrain farther out, take the same plan. Some objects read the ways' lines in
the feature tiles: the point placement beside the ways, the street lamps, the bridges' decks and the
crags of an arête. This page says why, and how the parts fit. The bytes are in the
[feature tile contract](src:specs/trailview-features.md).

## Why one ground plan

A road drawn from a centreline and a set of rules is hard to draw without faults, for four reasons. A
height field cannot hold a vertical face or two levels in one cell, so kerbs, walls and the legs of a
hairpin need something to cover the terrain. A swept profile cannot describe a region, so junctions,
ends and the insides of tight bends become special pieces without bound. When the stamps, the mask, the
mesh and the bake each derive the road, they agree only by discipline. And a decision at run time
that reads past a tile's buffer can differ between two tiles. The ground plan answers all four: it
describes the ground near the ways once, as areas, and the mesh, the stamps and the paint read that one result.

## The plan of a cell

The [ground plan crate](src:host/obc-ground-plan/README.md) builds one zoom-16 cell at a time. Its
inputs are the feature tiles about the cell, its stored terrain pages and the rule tables of
`data/trailview`. The build is a pure function of them: integers, ordered collections, no I/O. So the
native build and the WebAssembly build in the browser give the same bytes, and two cells that share a
border agree on it.

A build runs in [stages](src:host/obc-ground-plan/src/cell.rs):

1. The [way graph](src:host/obc-ground-plan/src/graph/mod.rs): the ways, their samples, the junctions,
   the crossings and the decks of the cell and its margin.
2. The [faces](src:host/obc-ground-plan/src/faces/mod.rs): the carriageways, the sidewalks, the kerbs,
   the shoulders, the verges and the water as polygons in plan, each with one owner and one surface.
   A junction is the union of its ways, and each inward corner gets a round of its class's radius.
3. The [heights](src:host/obc-ground-plan/src/faces/heights/mod.rs): a height for each face after the
   faces exist. A carriageway takes the plane of its way, a sidewalk its kerb over the road's edge,
   and a slope runs from the road's edge to the ground. A wall stands only where a slope has no room.
4. The [mesh](src:host/obc-ground-plan/src/mesh/mod.rs): a constrained triangulation of the faces with
   every polygon edge as a constraint, so no face is a sliver or a fold, and the
   [strip](src:host/obc-ground-plan/src/mesh/strip.rs) that meets the terrain at the border of the
   region that the cell owns.
5. The [records](src:host/obc-ground-plan/src/faces/records/mod.rs): the same faces as a compact block
   for the far look.

The rules come from tables, not from code: [`roads.json`](src:data/trailview/roads.json),
[`finishes.json`](src:data/trailview/finishes.json), [`waterways.json`](src:data/trailview/waterways.json)
and [`plan.json`](src:data/trailview/plan.json).

## Near the eye: the mesh

Plan workers build the cells about the eye with the
[bridge](src:builder/ground-plan-wasm/README.md), nearest first, and keep their blocks in one texture
([`model.ts`](src:builder/web/src/lib/trailview/terrain/model.ts)). The worker can keep the input for a nearby mesh when it builds the records.
If that input is gone when the mesh is needed, the worker builds it again.

A cell's mesh draws over the nodes of the finest terrain level, 18 or 17, within level 18's range
([`pieces.ts`](src:builder/web/src/lib/trailview/plan/pieces.ts)). It draws before the terrain, and the
[piece shader](src:builder/web/src/lib/trailview/plan/piece.wgsl) shades it with the looks of the ways
and of the ground. The meshes of a cell's storeys, the decks of its bridges, draw with it and cast
shadows.

The terrain needs no hole and no discard under a mesh. Its vertices inside the region that a mesh owns
sink under it ([`cells.wgsl`](src:builder/web/src/lib/trailview/plan/cells.wgsl),
[`terrain.wgsl`](src:builder/web/src/lib/trailview/terrain/terrain.wgsl)), and the strip, made of the
terrain's own vertices at that region's border, closes the mesh against the terrain. A strip vertex is
the terrain's vertex, made by the same code, so the two meet without a crack.

Tracks and steps get their sleepers, rails, treads and logs as
[details](src:builder/web/src/lib/trailview/plan/details.ts) on the storey's mesh. They fade out by a
dither with distance, and the look of the way's bed paints them past that.

## Farther out: the far look

Past the meshes the terrain draws the far look. The
[stamp pass](src:builder/web/src/lib/trailview/terrain/stamp.wgsl) reads the records of the cell that
holds each texel ([`model.wgsl`](src:builder/web/src/lib/trailview/terrain/model.wgsl)). It paints the ways into the feature mask. A second pass shapes the terrain with the heights of those faces. The GPU and
the CPU find the same face at a point: every side test is exact on integers.

The [stamps](src:builder/web/src/lib/trailview/terrain/stamp-core.wgsl) shape the ground for what the
records do not hold: the lakes, the sea, the rivers, the pads, the areas, the bridges below the near
levels and the cover over the tunnels.

At the end of the meshes' range, a piece fades out by a dither across the band where the terrain
morphs from level 18 to level 17, and the far look shows through. The frames resolve the dither, so
the handover is hard to see.

## Water

Lakes, the sea and river areas are meshes of their own, cut to each node and drawn at their level on
the drawn surface ([`water-mesh.ts`](src:builder/web/src/lib/trailview/terrain/water-mesh.ts)). A
stream or a river is a ribbon along its line. Near the eye the plan's mesh draws the water faces, the
beds and the banks, and a culvert's mouth where a way crosses a stream. The ribbon there draws only for
a stream that is thin on the screen, and the feature mask ends a ribbon at the edge of each way
([`water.wgsl`](src:builder/web/src/lib/trailview/terrain/water.wgsl)). A stream or a river inside a
lake or a river area draws no water face or bank of its own there: the area is its water. A river area's
water lies on the ground, so the river holds its level over the whole area, not over its own width
alone: banks inside the area would show through the water.

## Readers of the plan

The feature mask that the stamp pass writes is the one record of the ways for every other pass. The
ground look paints the ways from it ([`roads.wgsl`](src:builder/web/src/lib/trailview/ground/roads.wgsl)).
The forest, the plants, the rows of the fields and the rocks keep off the ways and the water by it
(`kept_off` of [`features.wgsl`](src:builder/web/src/lib/trailview/terrain/features.wgsl)). So nothing
grows on a road or in the water: all of them read the same plan. They keep at most 3 m off the edge of a
way: the records give the distance to a way exactly only that near it, so a wide crown reaches over the
road.

## Placement

Objects stand on the drawn surface. Each kind of `data/trailview/kinds.json` places its models
([`kind.ts`](src:builder/web/src/lib/trailview/kinds/kind.ts)), and a model at a point keeps out of the
ways. That placement, the street lamps, the bridges' decks and the crags of an arête read the ways'
lines of the feature tile and their cross-sections
([`section.ts`](src:builder/web/src/lib/trailview/roads/section.ts)), not the plan. Tunnels draw as ready-made [parts](src:builder/web/src/lib/trailview/structures/parts.ts): the
feature bake places them, and their boxes tell the terrain and the meshes where the ground does not
draw.

## A region is rules, not code

Roads differ between countries: a Swiss zebra is yellow, most others are white, and a give-way line has
many forms. All of this is data. A look in `data/trailview` holds marking colours, zebra colours,
give-way forms and dash lengths as [values by place](src:specs/trailview-tiles.md). One implementation
serves all regions. A new country needs a rule, not a branch.

## Looks

The looks of the ways are [procedural](src:builder/web/src/lib/trailview/roads/looks.wgsl). Asphalt
noise and rule lookups cost little in a shader, so a baked texture atlas would add memory and bake work
and save almost no frame time. Each detail fades to its mean when a pixel spans it, so the mesh and the
far look keep one colour. A track or a trail frays into the ground beside it: the look says what share
of the ground shows, and the piece shader mixes that share of the ground's colour into the way.

## Frame time, memory and the phone

Rendering speed comes first.

- **Work off the frame.** Workers build the cells while the renderer draws.
- **One mesh per cell.** A cell's mesh draws in a few draws, and the CPU culls the cells by view and
  range. The terrain draws past them as before.
- **Fixed pools.** The records and the meshes have fixed budgets, nearest cells first
  ([`budget.ts`](src:builder/web/src/lib/trailview/budget.ts)). A cell whose mesh does not fit draws as
  terrain, never as a hole.
- **The phone.** The same plan serves the phone's budget, with one plan worker and smaller pools; with
  `finest=17` the meshes draw over level 17.

## Read next

- [Feature tiles](src:specs/trailview-features.md): the alignment, the fields and the solver.
- [TrailView tiles and rules](src:specs/trailview-tiles.md): the rule fields and the values by place.
- [TrailView README](src:builder/web/src/lib/trailview/README.md): build, shots, flights and tests.
- [Terrain and elevation](../terrain/): the terrain that the roads stand on.
