# TrailView ruleset

The rules that the TrailView ground layers index and that the engine reads. The bake step
`planner/trailview-rules` checks them and bundles them as `rules.json`;
[specs/trailview-tiles.md](../../specs/trailview-tiles.md) defines the bundle and the region ids.

| Path | What it is |
| --- | --- |
| `materials.json` | The ground vocabulary: a material or lithology code is its index |
| `ids.json` | The region ids: an id is the index of its region and place |
| `regions/`, `packs/`, `styles/` | Rulesets, asset packs and house styles. A file inherits what it does not say from the file it `extends` |
| `ecoregions.json` | The RESOLVE ecoregions of Europe, simplified to about 1 km |
| `countries.json` | Natural Earth countries and first-level subdivisions: the places of a value by place |
| `kinds.json` | The feature kinds of `planner/trailview-features`: [specs/trailview-features.md](../../specs/trailview-features.md) |
| `ground.json` | The ground sources of the material and the lithology, in the order they apply: [specs/trailview-tiles.md](../../specs/trailview-tiles.md#ground-sources) |
| `roads.json` | The rules per class of road and track, from the most important down: the grade and smoothing of the road solver, the alignment and the sidewalks of the bake, the stamp profile of the engine, the cross-section of the ground plan (`half_m`, `shoulder_m`, `kerb_m`, `kerb_top_m`). The feature step's options: `half_m`, `shoulder_m` and the fields of the road solver |
| `road-paint.json` | OSM tag groups for finishes and markings. The viewer imports them and the ground plan compiles them into the feature baker and WASM. A change that affects baked widths needs a feature revision. |
| `finishes.json` | The caps of the half-width and the shoulder per finish of a way's top, in the order of the mask's surface code; null keeps the class's value. All of it is an option of the feature step |
| `parts.json` | The tunnel parts that the feature bake places: per group of road classes the look, the longest collar and wing wall, the least height of an underpass, whether an end opens in the rock (`groups`, the values of the prototype of the parts) and the inside of its tubes (`bore`: `road`, `track` or `rock`), and the rule values of the placement (`bake`; `narrow_bore_m` and the margins are those of `boreHalf` in `tunnels.ts`; `grade_default` is the steepest floor grade of a tube whose class has no `grade`; `vertex_gap_m` the least metres between two vertices of a tube). The feature step's option `parts` is `groups` and `bake`: [specs/trailview-features.md](../../specs/trailview-features.md#tunnel-parts). The builder of the parts, `host/obc-trailview-parts`, reads all of it: the sizes of the parts (`design`; `portal_cells`, `mesh_texels`, `sleeper_m`, `void_m` and `lift_m` are those of the viewer), the colours of each look (`looks`) and of the inside of a tube (`inside`, those of `tunnels.ts`) |
| `plan.json` | The rules of the ground plan: the ranks of its surfaces, how two kinds of way meet at a junction (`pairs`), the heights and the dimensions of decks, railings and piers. The feature step reads `structures.deck_min_m` for levels. The mesh uses `structures.pier_depth_m` for piers |
| `waterways.json` | The rules per `waterway` value of the river and stream kinds: the width without a `width` tag, the longest culvert, the cover of a road over a culvert and the most that it lifts the road, the widest water that an untagged way crosses on a culvert (`culvert_width_m`), the bank top that the level keeps under (`freeboard_m`, `bank_m`), the curve that the ground plan draws through a waterway's vertices (`curve_turn_max_deg`, `curve_off_max_m`), the ground plan's bed depth and bank (`depth_m`, `bank_slope`, `bank_reach_m`, `bank_steepest`), the depth under the terrain past which the water is underground: the feature step gives it no level and the ground plan draws none (`underground_m`), and the stamp profile of the engine. All but the bed depth, the bank and the stamp profile are options of the feature step |

## Test

```sh
uv run --locked --group trailview python -m tools.trailview.rules
```

## Pitfalls

- Codes in `materials.json` are indexes in the ground tiles. Append only.
- A region id is a region and a place: one id per region, and one per country or subdivision
  that its pack's `style` or a value by place of its look names. A new region or place appends its
  id to `ids.json`, as the check says; the region tiles of other regions keep their bytes. Append
  only: a renamed region takes a new id, and the old one stays unused. `obc tune scope` and CI
  refuse a moved id. One byte holds 255 ids, unused ones included, and a subregion takes one for
  each place that it inherits.
- A pack names the engine's models (`builder/web/src/lib/trailview/models/trees/` and `plants/`).
  A new species in a pack needs its model there, or the check fails. A pack holds 32 tree species,
  16 shrubs and 16 ground plants at most, and `styles/` 63 house styles.
