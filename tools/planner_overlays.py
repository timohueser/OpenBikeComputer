"""Derive the route network and access tiles from the overlay index of the routing package, on the roads of the basemap."""

import argparse
from array import array
from contextlib import closing
import gzip
import json
import math
from pathlib import Path
import sqlite3
import sys

from . import planner_geo as geo, planner_mvt as mvt, step_request

LAYERS = ("cycling", "hiking", "mtb", "access", "routes")
# The basemap's deepest zoom. The planner draws deeper zooms from these tiles.
MAX_ZOOM = 14
# The planner draws a route line as a band from this zoom, wider than the road that the line follows.
ROAD_ZOOM = 12
# Tile units around each tile: line joins and caps at the edge draw without a seam.
BUFFER = 64
# Half a screen pixel of a 512 pixel tile.
TOLERANCE = 4
# The basemap simplifies each road by 0.1 pixel of a 256 pixel tile, 1.6 units, also at the deepest zoom (`Roads` of
# Protomaps). The margin covers the rounding of both archives.
ROAD_TOLERANCE = 2


def coordinates(blob):
    """The Postcard `Vec<[i32;2]>` of the overlay index as flat Web Mercator pairs from 0 to 1."""
    count, i = mvt.read_varint(blob, 0)
    values = []
    for _ in range(count * 2):
        value, i = mvt.read_varint(blob, i)
        values.append(value >> 1 ^ -(value & 1))
    if i != len(blob): raise ValueError("Trailing overlay coordinate data")
    points, lon, lat = array("d"), 0, 0
    for dlon, dlat in zip(values[::2], values[1::2]):
        lon, lat = lon + dlon, lat + dlat
        points.extend(geo.mercator(lon / 1e6, lat / 1e6, 0))
    return points


def properties(kind, attributes, routes, visible, roads):
    """The tile properties of one feature and the IDs of the routes it names.

    A route line names only the routes that its zoom draws. The tile's `routes` layer holds their details once.
    With `roads`, a route line on a road names the class of the road; without it, lines of different roads join."""
    if kind == "access":
        return {key: json.dumps(value, separators=(",", ":"), sort_keys=True) if isinstance(value, (list, dict)) else value
                for key, value in attributes.items()}, []
    members = [routes[identity] for identity in attributes["routes"] if visible(routes[identity]["rank"])]
    result = {"rank": attributes["rank"], "ref": attributes["ref"], "routes": json.dumps([route["id"] for route in members])}
    if roads and attributes.get("road"): result["road"] = attributes["road"]
    # Members are in rank order; the first route with a trail blaze marks the way.
    marker = next((route["symbol"] for route in members if route["symbol"]), "")
    if kind == "hiking" and marker: result["marker"] = marker
    return result, [route["id"] for route in members]


def gap(point, a, b):
    """The squared distance of `point` from the segment from `a` to `b`."""
    dx, dy, x, y = b[0] - a[0], b[1] - a[1], point[0] - a[0], point[1] - a[1]
    t = min(1, max(0, (x * dx + y * dy) / (dx * dx + dy * dy))) if dx or dy else 0
    return (x - dx * t) ** 2 + (y - dy * t) ** 2


def simplify(points, tolerance, keep=None):
    """Douglas-Peucker on the units of one zoom, rounded. It keeps the end points and each point that `keep` marks."""
    keep = list(keep or [False] * len(points))
    keep[0] = keep[-1] = True
    anchors = [i for i, kept in enumerate(keep) if kept]
    pending = list(zip(anchors, anchors[1:]))
    while pending:
        first, last = pending.pop()
        furthest, distance = None, tolerance * tolerance
        for i in range(first + 1, last):
            if (d := gap(points[i], points[first], points[last])) > distance: furthest, distance = i, d
        if furthest is not None:
            keep[furthest] = True
            pending += [(first, furthest), (furthest, last)]
    line = [(round(x), round(y)) for (x, y), kept in zip(points, keep) if kept]
    return [p for i, p in enumerate(line) if not i or p != line[i - 1]]


def follow(run, roads):
    """A run of the deepest zoom on the basemap's line of the road under it.

    The planner draws zooms far past the deepest tiles, where two lines that were simplified apart lie pixels apart. The
    run keeps each point that is a point of the line of its road, moved onto it, and drops what the basemap dropped.
    `roads` maps each point of the roads of the basemap tile to the points next to it on their lines."""
    points, keep = list(run), [False] * len(run)
    for i, (x, y) in enumerate(run):
        beside = run[max(i - 1, 0):i] + run[i + 1:i + 2]
        for point in ((x + dx, y + dy) for dx in (0, -1, 1) for dy in (0, -1, 1)):
            # A road that only crosses the run has a point there too, but its line leaves the run.
            if any(gap(q, point, other) <= ROAD_TOLERANCE ** 2 for other in roads.get(point, ()) for q in beside):
                points[i], keep[i] = point, True
                break
    return simplify(points, ROAD_TOLERANCE, keep)


def road_points(basemap, x, y):
    """Each point of the `roads` of the basemap archive's tile of the deepest zoom, with the points next to it on their
    lines."""
    from pmtiles.reader import MmapSource, Reader
    with basemap.open("rb") as file:
        tile = Reader(MmapSource(file)).get(MAX_ZOOM, x, y)
    points = {}
    for line in mvt.lines(gzip.decompress(tile) if tile[:2] == b"\x1f\x8b" else tile, "roads") if tile else ():
        for i, point in enumerate(line):
            points.setdefault(point, set()).update(line[max(i - 1, 0):i] + line[i + 1:i + 2])
    return points


def tiles_of(points, zoom):
    """Each tile of the zoom that the line crosses, with its runs in tile units. Each segment is clipped alone. The
    deepest zoom keeps every point for `follow`."""
    scale = (1 << zoom) * mvt.EXTENT
    line = [(x * scale, y * scale) for x, y in zip(points[0::2], points[1::2])]
    line = simplify(line, TOLERANCE, [True] * len(line) if zoom == MAX_ZOOM else None)
    tiles = {}
    for (x0, y0), (x1, y1) in zip(line, line[1:]):
        for tx in range((min(x0, x1) - BUFFER) // mvt.EXTENT, (max(x0, x1) + BUFFER) // mvt.EXTENT + 1):
            for ty in range((min(y0, y1) - BUFFER) // mvt.EXTENT, (max(y0, y1) + BUFFER) // mvt.EXTENT + 1):
                ax, ay, dx, dy = x0 - tx * mvt.EXTENT, y0 - ty * mvt.EXTENT, x1 - x0, y1 - y0
                low, high = -BUFFER, mvt.EXTENT + BUFFER
                t0, t1 = 0.0, 1.0
                # Liang-Barsky: the part of the segment inside the buffered tile.
                for p, q in ((-dx, ax - low), (dx, high - ax), (-dy, ay - low), (dy, high - ay)):
                    if p == 0:
                        if q < 0: t0 = 2
                    elif p < 0: t0 = max(t0, q / p)
                    else: t1 = min(t1, q / p)
                if t0 > t1: continue
                start = (round(ax + t0 * dx), round(ay + t0 * dy))
                end = (round(ax + t1 * dx), round(ay + t1 * dy))
                runs = tiles.setdefault((tx, ty), [])
                if not runs or runs[-1][-1] != start: runs.append([start])
                if end != runs[-1][-1]: runs[-1].append(end)
    return {tile: [run for run in runs if len(run) > 1] for tile, runs in tiles.items() if any(len(run) > 1 for run in runs)}


def reverse(points):
    return array("d", (v for i in range(len(points) - 2, -1, -2) for v in points[i:i + 2]))


def merge(lines):
    """Join (id, points) lines through each node where exactly two of them end. A chain keeps its first ID."""
    ends = {}
    for index, (_, points) in enumerate(lines):
        for node in (tuple(points[:2]), tuple(points[-2:])): ends.setdefault(node, []).append(index)
    used = [False] * len(lines)
    for first, (identity, points) in enumerate(lines):
        if used[first]: continue
        used[first] = True
        sides = []
        for node in (tuple(points[-2:]), tuple(points[:2])):
            pieces = []
            while len(ends[node]) == 2 and (other := next((i for i in ends[node] if not used[i]), None)) is not None:
                used[other] = True
                piece = lines[other][1]
                if tuple(piece[:2]) != node: piece = reverse(piece)
                pieces.append(piece)
                node = tuple(piece[-2:])
            sides.append(pieces)
        chain = array("d")
        for piece in reversed(sides[1]): chain += reverse(piece)[:-2]
        chain += points
        for piece in sides[0]: chain += piece[2:]
        yield identity, chain


def derive(index, basemap, destination, credit):
    """Write one vector tile pyramid with the `cycling`, `hiking`, `mtb`, `access` and `routes` layers of the overlay index.
    Its deepest lines follow the roads of the `basemap` archive. `credit` is the attribution of the OSM data."""
    from pmtiles.tile import Compression, TileType, zxy_to_tileid
    from pmtiles.writer import write

    with closing(sqlite3.connect(f"{index.resolve().as_uri()}?mode=ro", uri=True)) as db:
        package, coverage = db.execute("SELECT package, coverage FROM metadata").fetchone()
        routes = {identity: json.loads(value) for identity, value in db.execute("SELECT id, properties FROM routes")}
        geometries, attributes, features, zooms = {}, {}, [], {}
        for kind, cycling, walking, geometry, way, blob, attribute, value in db.execute(
                """SELECT f.kind, f.cycling_minzoom, f.walking_minzoom, g.id, g.way, g.coordinates, a.id, a.properties
                   FROM features f JOIN geometries g ON g.id=f.geometry JOIN attributes a ON a.id=f.attributes ORDER BY f.id"""):
            # Deeper features ride in the deepest tiles; the planner's filters show them from their own zoom.
            minimum = min(MAX_ZOOM, math.floor(min(z for z in (cycling, walking) if z is not None)))
            if geometry not in geometries: geometries[geometry] = coordinates(blob)
            if attribute not in attributes: attributes[attribute] = json.loads(value)
            if kind == "access":
                # The planner shows the access of each travel mode from the zoom that the overlay index chose.
                attributes[attribute].update({f"{mode}_minzoom": int(z) for mode, z in (("cycling", cycling), ("walking", walking)) if z is not None})
            # The overlay index chooses the zoom of each rank: a route line appears with its highest ranked route.
            if kind != "access": zooms[attributes[attribute]["rank"]] = minimum
            features.append((minimum, kind, way, attribute, geometry))
    min_zoom = min(f[0] for f in features)
    tiles = {}
    for zoom in range(min_zoom, MAX_ZOOM + 1):
        visible = lambda rank: zooms.get(rank, max(zooms.values())) <= zoom
        values, groups, lines = {}, {}, []
        for minimum, kind, way, attribute, geometry in features:
            if minimum > zoom: continue
            if (kind, attribute) not in values: values[kind, attribute] = properties(kind, attributes[attribute], routes, visible, zoom >= ROAD_ZOOM)
            tags, members = values[kind, attribute]
            if kind == "access": lines.append((kind, way, tags, members, geometries[geometry]))
            else: groups.setdefault((kind, json.dumps(tags, sort_keys=True)), (tags, members, []))[2].append((way, geometries[geometry]))
        # A route line has no way details, so one feature draws a whole stretch of equal routes.
        for (kind, _), (tags, members, group) in groups.items():
            lines += [(kind, identity, tags, members, points) for identity, points in merge(group)]
        runs, layers, named = {}, {}, {}
        for kind, identity, tags, members, points in lines:
            for tile, parts in tiles_of(points, zoom).items():
                runs.setdefault(tile, []).append((kind, identity, tags, members, parts))
        for (x, y), content in runs.items():
            roads = road_points(basemap, x, y) if zoom == MAX_ZOOM else None
            for kind, identity, tags, members, parts in content:
                if roads is not None: parts = [line for line in (follow(part, roads) for part in parts) if len(line) > 1]
                if not parts: continue
                layers.setdefault((x, y), {}).setdefault(kind, mvt.Layer(kind)).add(identity, tags, mvt.LINESTRING, mvt.line(parts))
                named.setdefault((x, y), set()).update(members)
        for tile, identities in named.items():
            catalogue = layers[tile]["routes"] = mvt.Layer("routes")
            for identity in sorted(identities):
                route = routes[identity]
                catalogue.add(identity, {k: v for k, v in route.items() if k != "id" and v not in ("", None)}, mvt.POINT, [9, 0, 0])
        for (x, y), content in layers.items():
            data = b"".join(content[name].encode() for name in LAYERS if name in content)
            tiles[zxy_to_tileid(zoom, x, y)] = gzip.compress(data, mtime=0)
        print(f"Overlay zoom {zoom}: {len(layers)} tiles", flush=True)
    west, south, east, north = json.loads(coverage)
    destination.parent.mkdir(parents=True, exist_ok=True)
    # An interrupted bake leaves no archive that looks complete.
    partial = destination.with_name(destination.name + ".partial")
    with write(partial) as writer:
        for tile in sorted(tiles):
            writer.write_tile(tile, tiles[tile])
        e7 = lambda value: round(value * 1e7)
        writer.finalize({"tile_type": TileType.MVT, "tile_compression": Compression.GZIP,
                         "min_lon_e7": e7(west), "min_lat_e7": e7(south), "max_lon_e7": e7(east), "max_lat_e7": e7(north),
                         "center_zoom": min_zoom, "center_lon_e7": e7((west + east) / 2), "center_lat_e7": e7((south + north) / 2)}, {
            "name": "OpenBikeComputer route networks and access",
            "attribution": f'<a href="https://www.openstreetmap.org/copyright">Route networks & access {credit}</a>',
            "routing_package": package,
            "vector_layers": [{"id": name, "minzoom": min_zoom, "maxzoom": MAX_ZOOM} for name in LAYERS]})
    partial.replace(destination)
    return {"tiles": len(tiles), "bytes": sum(map(len, tiles.values()))}


def step():
    """The `obc data` step `planner/overlays`: `overlays.pmtiles` from the overlay index of `planner/routing`, on the
    roads of `planner/basemap`."""
    request = step_request.read()
    index = Path(request["layers"]["planner/routing"]["routing/overlays.sqlite"])
    basemap = Path(request["layers"]["planner/basemap"]["basemap.pmtiles"])
    output = Path(request["output"]) / "overlays.pmtiles"
    step_request.metrics(request, derive(index, basemap, output, request["options"]["attribution"]))


def main():
    # The step gets its credit in its options, so only this command line reads the registry.
    from . import data_registry

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("index", type=Path, help="routing/overlays.sqlite")
    parser.add_argument("basemap", type=Path, help="basemap.pmtiles")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    print(derive(args.index, args.basemap, args.output, data_registry.attribution("osm-planet")))


if __name__ == "__main__":
    step() if sys.argv[1:] == ["--step"] else main()
