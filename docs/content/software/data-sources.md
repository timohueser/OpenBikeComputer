---
title: Data sources
description: The external data that each product reads, where, for what, and under which licence.
copy: ai
layout: wide
---

# Data sources

OpenBikeComputer makes its maps, routes, search and TrailView from external open data. Each
dataset, asset and tool that a bake reads is a row of the
[source registry](src:data/sources.toml). The guide build makes the tables of this page from that
file, so the page always shows the current registry.

## Why these sources

The licence comes first: it must let us publish what we bake from the data. The registry records
the licence and the credit of each source, and a data source or an asset without a licence is
blocked. Each product shows the credit exactly as the registry states it.

OpenStreetMap is the base of the maps, the routes and the search. Its contributors map trails and
tracks, and any rider can correct an error.

For the maps, the routes and the terrain, the bake starts from sources with worldwide coverage. Where a country or a continent publishes finer open data, the products also read it there:
the national terrain models, the Swiss canopy model, the HR-WSI snow layer and the CORINE land
cover of Europe. Elsewhere the canopy reads a global model from satellite imagery, corrected
against the Swiss one. The lithology layer uses geological maps where they have coverage.

Some countries publish their signed routes as open data. The registry holds these route sources
for the route catalog: the row of a source gives its licence and credit, and its route
description in `data/routes/` says which layers and fields of its files make a route. So a new
country needs a description, not new code.

The [registry contract](src:specs/obc-data-registry.md) defines the registry, how each layer reads its sources,
and where each credit goes.

## By product and layer

**Used by** names what reads the source: `device` (the device maps), `planner` (the route
planner: basemap, terrain, routes, climate and snow), `search` (the planner search) and
`trailview` (the TrailView layers of the planner). The use of a source says which layer reads it.

```sources
table: used_by
```

## By country or area

A national source names the Geofabrik areas that it covers. The table shows the extent of other sources in degrees west, south, east and north. It lists a
source as Global when the registry gives neither areas nor an extent.

```sources
table: areas
```

## Licences and credits

The credit is the text that a product shows. **Redistribute** is the `redistribute` key that the
[registry contract](src:specs/obc-data-registry.md) defines: whether the licence lets us give the upstream
files to others.

```sources
table: licences
```
