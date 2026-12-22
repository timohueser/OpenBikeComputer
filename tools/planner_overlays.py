"""Derive the route network and access tiles from the overlay index of the routing package, on the roads of the basemap."""

import argparse
from array import array
from contextlib import closing
import functools
import gzip
from itertools import groupby
import json
import math
from pathlib import Path
import sqlite3
import sys

from . import planner_geo as geo, planner_mvt as mvt, step_pool, step_request

LAYERS = ("cycling", "hiking", "mtb", "access", "routes")
# The basemap's deepest zoom. The planner draws deeper zooms from these tiles.
MAX_ZOOM = 14
# The zoom of a block of the overlay index and of `ways.sqlite`: a block is the tile `x * 512 + y` of this zoom.
BLOCK_ZOOM = 9
# The planner draws a route line as a band from this zoom, wider than the road that the line follows.
ROAD_ZOOM = 12
# Tile units around each tile: line joins and caps at the edge draw without a seam.
BUFFER = 64
# Half a screen pixel of a 512 pixel tile; the deepest zoom keeps the full precision for overzoom.
TOLERANCE = 4
# The offsets of a tile unit's neighbourhood, nearest first.
NEAREST = sorted(((dx, dy) for dx in (-1, 0, 1) for dy in (-1, 0, 1)), key=lambda d: d[0] ** 2 + d[1] ** 2)
# At the deepest zoom Planetiler simplifies each way by a unit, then Protomaps each merged road by 0.1 pixel of a 256
# pixel tile, 1.6 units (`Roads`). So each point of a way lies this close to the basemap's line of its road, with the
# rounding of both archives.
ROAD_TOLERANCE = 3
# The lower mode zoom of a feature of the overlay index.
MINIMUM = "min(coalesce(f.cycling_minzoom, f.walking_minzoom), coalesce(f.walking_minzoom, f.cycling_minzoom))"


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
    """The tile properties of one feature and the IDs of the routes it names. `routes` gives the properties of a route ID.

    A route line names only the routes that its zoom draws. The tile's `routes` layer holds their details once.
    With `roads`, a route line on a road names the class of the road; without it, lines of different roads join."""
    if kind == "access":
        return {key: json.dumps(value, separators=(",", ":"), sort_keys=True) if isinstance(value, (list, dict)) else value
                for key, value in attributes.items()}, []
    members = [route for route in map(routes, attributes["routes"]) if visible(route["rank"])]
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


def rounded(points):
    """The points in whole units, without repeats."""
    line = [(round(x), round(y)) for x, y in points]
    return [p for i, p in enumerate(line) if not i or p != line[i - 1]]


def simplify(points, tolerance):
    """Douglas-Peucker on the units of one zoom, rounded. It keeps the end points."""
    keep = [False] * len(points)
    keep[0] = keep[-1] = True
    pending = [(0, len(points) - 1)]
    while pending:
        first, last = pending.pop()
        furthest, distance = None, tolerance * tolerance
        for i in range(first + 1, last):
            if (d := gap(points[i], points[first], points[last])) > distance: furthest, distance = i, d
        if furthest is not None:
            keep[furthest] = True
            pending += [(first, furthest), (furthest, last)]
    return rounded(p for p, kept in zip(points, keep) if kept)


def follow(run, roads):
    """A run of the deepest zoom on the basemap's line of the road under it.

    The planner draws zooms far past the deepest tiles, where two lines that were simplified apart lie pixels apart. The
    run keeps each point that is a point of the line of its road, moved onto it, and drops what the basemap dropped.
    `roads` maps each point of the roads of the basemap tile to the points next to it on their lines."""
    on = lambda p, q: any(gap(q, p, other) <= ROAD_TOLERANCE ** 2 for other in roads.get(p, ()))
    points, keep = list(run), [False] * len(run)
    keep[0] = keep[-1] = True
    for i, here in enumerate(run):
        # A road that crosses the run at more than 45 degrees passes farther than ROAD_TOLERANCE from the run's next
        # points beyond twice that distance.
        sides = [next((run[j] for j in steps if math.dist(run[j], here) > 2 * ROAD_TOLERANCE), None)
                 for steps in (range(i + 1, len(run)), range(i - 1, -1, -1))]
        for dx, dy in NEAREST:
            point = (here[0] + dx, here[1] + dy)
            if any(on(point, q) for q in sides if q):
                points[i], keep[i] = point, True
                break
    pins, line = [i for i, kept in enumerate(keep) if kept], []
    for a, b in zip(pins, pins[1:]):
        # Along a segment of a basemap road the basemap dropped each point of the way, also where the run turns off at a
        # point that the road dropped. Elsewhere the run keeps the unit of the deepest zoom.
        tolerance = ROAD_TOLERANCE if on(points[a], points[b]) or on(points[b], points[a]) else 1
        line += simplify(points[a:b + 1], tolerance)[1 if line else 0:]
    return line


def road_points(tile):
    """Each point of the `roads` of a basemap tile, with the points next to it on their lines."""
    points = {}
    for line in mvt.lines(gzip.decompress(tile) if tile[:2] == b"\x1f\x8b" else tile, "roads") if tile else ():
        for i, point in enumerate(line):
            points.setdefault(point, set()).update(line[max(i - 1, 0):i] + line[i + 1:i + 2])
    return points


def tiles_of(points, zoom, every=False):
    """Each tile of the zoom that the line crosses, with its runs in tile units. Each segment is clipped alone. With
    `every` the line keeps each point."""
    scale = (1 << zoom) * mvt.EXTENT
    line = [(x * scale, y * scale) for x, y in zip(points[0::2], points[1::2])]
    line = rounded(line) if every else simplify(line, 1 if zoom == MAX_ZOOM else TOLERANCE)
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


def lines_of(db, blocks, zoom, routes, zooms):
    """The lines that `zoom` draws from the features of `blocks`, each feature once: (kind, ID, tags, route IDs, points)."""
    visible = lambda rank: zooms.get(rank, max(zooms.values())) <= zoom
    seen, geometries, values, groups, result = set(), {}, {}, {}, []
    # Deeper features ride in the deepest tiles; the planner's filters show them from their own zoom.
    for kind, cycling, walking, geometry, way, blob, attribute, value in db.execute(
            f"""SELECT f.kind, f.cycling_minzoom, f.walking_minzoom, g.id, g.way, g.coordinates, a.id, a.properties
                FROM features f JOIN geometries g ON g.id=f.geometry JOIN attributes a ON a.id=f.attributes
                WHERE f.block IN ({",".join("?" * len(blocks))}) AND {MINIMUM} < ? ORDER BY f.id""",
            (*blocks, zoom + 1 if zoom < MAX_ZOOM else math.inf)):
        if (geometry, kind) in seen: continue
        seen.add((geometry, kind))
        if geometry not in geometries: geometries[geometry] = coordinates(blob)
        if (kind, attribute) not in values:
            details = json.loads(value)
            if kind == "access":
                # The planner shows the access of each travel mode from the zoom that the overlay index chose.
                details.update({f"{mode}_minzoom": int(z) for mode, z in (("cycling", cycling), ("walking", walking)) if z is not None})
            values[kind, attribute] = properties(kind, details, routes, visible, zoom >= ROAD_ZOOM)
        tags, members = values[kind, attribute]
        if kind == "access": result.append((kind, way, tags, members, geometries[geometry]))
        else: groups.setdefault((kind, json.dumps(tags, sort_keys=True)), (tags, members, []))[2].append((way, geometries[geometry]))
    # A route line has no way details, so one feature draws a whole stretch of equal routes.
    for (kind, _), (tags, members, group) in groups.items():
        result += [(kind, identity, tags, members, points) for identity, points in merge(group)]
    return result


def draw(lines, zoom, inside, routes, roads):
    """The tiles of `zoom` that `inside` takes, as {(x, y): gzip MVT}."""
    from pmtiles.tile import zxy_to_tileid

    # In the order of the tiles of their first points, the lines read each basemap tile about once.
    if zoom == MAX_ZOOM: lines.sort(key=lambda line: zxy_to_tileid(MAX_ZOOM, *(int(v * (1 << MAX_ZOOM)) for v in line[4][:2])))
    layers, named = {}, {}
    for kind, identity, tags, members, points in lines:
        for tile, runs in tiles_of(points, zoom, every=zoom == MAX_ZOOM).items():
            if not inside(*tile): continue
            if zoom == MAX_ZOOM: runs = [line for line in (follow(run, roads(*tile)) for run in runs) if len(line) > 1]
            if not runs: continue
            layers.setdefault(tile, {}).setdefault(kind, mvt.Layer(kind)).add(identity, tags, mvt.LINESTRING, mvt.line(runs))
            named.setdefault(tile, set()).update(members)
    for tile, identities in named.items():
        catalogue = layers[tile]["routes"] = mvt.Layer("routes")
        for identity in sorted(identities):
            catalogue.add(identity, {k: v for k, v in routes(identity).items() if k != "id" and v not in ("", None)}, mvt.POINT, [9, 0, 0])
    return {tile: gzip.compress(b"".join(content[name].encode() for name in LAYERS if name in content), mtime=0)
            for tile, content in layers.items()}


def connect(index):
    return closing(sqlite3.connect(f"{index.resolve().as_uri()}?mode=ro", uri=True))


def unit_tiles(job):
    """The tiles of `zoom` under the tile `unit` of `level`, from the features of its blocks, as (tile ID, bytes) in
    tile-ID order. A tile's buffer reaches into the ring of blocks around those under it."""
    from pmtiles.reader import MmapSource, Reader
    from pmtiles.tile import zxy_to_tileid

    index, basemap, zooms, zoom, level, (ux, uy) = job
    shift, ring = BLOCK_ZOOM - level, int(level < BLOCK_ZOOM)
    under = [x * 512 + y for x in range((ux << shift) - ring, (ux + 1 << shift) + ring)
             for y in range((uy << shift) - ring, (uy + 1 << shift) + ring)]
    inside = lambda x, y: (x >> zoom - level, y >> zoom - level) == (ux, uy)
    with connect(index) as db, basemap.open("rb") as file:
        reader = Reader(MmapSource(file))
        roads = functools.lru_cache(maxsize=64)(lambda x, y: road_points(reader.get(MAX_ZOOM, x, y)))
        routes = functools.lru_cache(maxsize=1 << 14)(
            lambda identity: json.loads(db.execute("SELECT properties FROM routes WHERE id=?", (identity,)).fetchone()[0]))
        made = draw(lines_of(db, under, zoom, routes, zooms), zoom, inside, routes, roads)
    return sorted((zxy_to_tileid(zoom, *key), data) for key, data in made.items())


def derive(index, basemap, destination, credit):
    """Write one vector tile pyramid with the `cycling`, `hiking`, `mtb`, `access` and `routes` layers of the overlay index.
    Its deepest lines follow the roads of the `basemap` archive. `credit` is the attribution of the OSM data. The pool makes
    the tiles of each unit, and they are written in tile-ID order."""
    from pmtiles.tile import Compression, TileType, zxy_to_tileid
    from pmtiles.writer import write

    destination.parent.mkdir(parents=True, exist_ok=True)
    # An interrupted bake leaves no archive that looks complete.
    partial = destination.with_name(destination.name + ".partial")
    with connect(index) as db:
        if db.execute("PRAGMA user_version").fetchone()[0] != 4: raise ValueError("overlays.sqlite is not format 4")
        package, coverage = db.execute("SELECT package, coverage FROM metadata").fetchone()
        # The overlay index chooses the zoom of each rank: a route line appears with its highest ranked route.
        zooms = {rank: min(MAX_ZOOM, math.floor(z)) for rank, z in db.execute(
            f"""SELECT json_extract(a.properties, '$.rank'), min({MINIMUM}) FROM features f JOIN attributes a ON a.id=f.attributes
                WHERE f.kind!='access' GROUP BY 1""")}
        min_zoom = min(MAX_ZOOM, math.floor(db.execute(f"SELECT min({MINIMUM}) FROM features f").fetchone()[0]))
        blocks = [divmod(block, 512) for (block,) in db.execute("SELECT DISTINCT block FROM features")]
    # One stream of jobs, so that the pool goes on to the next zoom while it ends one. A job is a block, and below the
    # block zoom a tile, also one that only the ring of its blocks reaches.
    jobs = []
    for zoom in range(min_zoom, MAX_ZOOM + 1):
        level = min(zoom, BLOCK_ZOOM)
        shift, ring = BLOCK_ZOOM - level, int(level < BLOCK_ZOOM)
        near = range(-ring, ring + 1)
        clamp = lambda v: min(max(v, 0), 511)
        units = {(clamp(x + dx) >> shift, clamp(y + dy) >> shift) for x, y in blocks for dx in near for dy in near}
        jobs += [(index, basemap, zooms, zoom, level, unit)
                 for unit in sorted(units, key=lambda unit: zxy_to_tileid(level, *unit))]
    tiles, size = 0, 0
    workers = step_pool.worker_count(512 << 20)
    with step_pool.pool(workers) as pool, write(partial) as writer:
        # At most 4 results per worker wait to be written, so a slow block does not hold all those after it.
        results = zip(jobs, pool.map(unit_tiles, jobs, buffersize=4 * workers))
        for zoom, units in groupby(results, key=lambda result: result[0][3]):
            count = 0
            for _, made in units:
                for tile, data in made:
                    writer.write_tile(tile, data)
                    count, size = count + 1, size + len(data)
            tiles += count
            print(f"Overlay zoom {zoom}: {count} tiles", flush=True)
        west, south, east, north = json.loads(coverage)
        e7 = lambda value: round(value * 1e7)
        writer.finalize({"tile_type": TileType.MVT, "tile_compression": Compression.GZIP,
                         "min_lon_e7": e7(west), "min_lat_e7": e7(south), "max_lon_e7": e7(east), "max_lat_e7": e7(north),
                         "center_zoom": min_zoom, "center_lon_e7": e7((west + east) / 2), "center_lat_e7": e7((south + north) / 2)}, {
            "name": "OpenBikeComputer route networks and access",
            "attribution": f'<a href="https://www.openstreetmap.org/copyright">Route networks & access {credit}</a>',
            "routing_package": package,
            "vector_layers": [{"id": name, "minzoom": min_zoom, "maxzoom": MAX_ZOOM} for name in LAYERS]})
    partial.replace(destination)
    return {"tiles": tiles, "bytes": size}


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
