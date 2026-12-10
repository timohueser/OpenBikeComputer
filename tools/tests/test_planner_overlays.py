"""The overlay archive draws each zoom's routes and the access rules, with their details in the tiles."""

import gzip
import json
import math
from pathlib import Path
import sqlite3
import tempfile
import unittest

from tools import planner_geo as geo
from tools import planner_mvt as mvt
from tools import planner_overlays as overlays


def blob(points):
    """The overlay index geometry: Postcard `Vec<[i32;2]>` of microdegree differences."""
    values, previous = [], (0, 0)
    for point in points:
        values += [round(point[0] * 1e6) - previous[0], round(point[1] * 1e6) - previous[1]]
        previous = (round(point[0] * 1e6), round(point[1] * 1e6))
    return mvt.varint(len(points)) + b"".join(mvt.varint(mvt.zigzag(v)) for v in values)


def blocks(points):
    """The blocks of the overlay index that the boxes of the segments of `points` touch, grown by 1/32 of a block."""
    tiles = [geo.mercator(*point, overlays.BLOCK_ZOOM) for point in points]
    span = lambda a, b: range(math.floor(min(a, b) - 1 / 32), math.floor(max(a, b) + 1 / 32) + 1)
    return sorted({x * 512 + y for (ax, ay), (bx, by) in zip(tiles, tiles[1:]) for x in span(ax, bx) for y in span(ay, by)})


def index(path, routes, geometries, attributes, features):
    """An overlay index with the rows of each table; a feature has a row for each block of its geometry."""
    lines = {i: points for i, _, points in geometries}
    with sqlite3.connect(path) as db:
        db.executescript("""PRAGMA user_version=4;
            CREATE TABLE metadata(package TEXT, coverage TEXT); CREATE TABLE routes(id INTEGER PRIMARY KEY, properties TEXT);
            CREATE TABLE geometries(id INTEGER PRIMARY KEY, way INTEGER, points INTEGER, coordinates BLOB);
            CREATE TABLE attributes(id INTEGER PRIMARY KEY, properties TEXT);
            CREATE TABLE features(id INTEGER PRIMARY KEY, block INTEGER, kind TEXT, cycling_minzoom REAL, walking_minzoom REAL,
                geometry INTEGER, attributes INTEGER);""")
        db.execute("INSERT INTO metadata VALUES (?, ?)", ("a" * 64, "[7.8,47.9,7.9,48.0]"))
        db.executemany("INSERT INTO routes VALUES (?, ?)", [(k, json.dumps(v)) for k, v in routes.items()])
        db.executemany("INSERT INTO geometries VALUES (?, ?, ?, ?)", [(i, way, len(points), blob(points)) for i, way, points in geometries])
        db.executemany("INSERT INTO attributes VALUES (?, ?)", [(k, json.dumps(v)) for k, v in attributes.items()])
        db.executemany("INSERT INTO features(block, kind, cycling_minzoom, walking_minzoom, geometry, attributes) VALUES (?, ?, ?, ?, ?, ?)",
                       [(block, *feature) for feature in features for block in blocks(lines[feature[3]])])
    db.close()


def basemap(path, tile=(0, 0), roads=()):
    """A basemap archive whose zoom 14 `tile` has the lines of `roads` in tile units."""
    from pmtiles.tile import Compression, TileType, zxy_to_tileid
    from pmtiles.writer import write
    layer = mvt.Layer("roads")
    for identity, road in enumerate(roads):
        layer.add(identity, {}, mvt.LINESTRING, mvt.line([road]))
    with write(path) as writer:
        writer.write_tile(zxy_to_tileid(14, *tile), gzip.compress(layer.encode()))
        writer.finalize({"tile_type": TileType.MVT, "tile_compression": Compression.GZIP}, {})


def layers(tile):
    """Each layer of a tile as {feature ID: properties}."""
    result = {}
    for _, layer in mvt.fields(gzip.decompress(tile)):
        parts = list(mvt.fields(layer))
        keys = [v.decode() for f, v in parts if f == 3]
        values = [next(v.decode() if f == 1 else v for f, v in mvt.fields(value)) for f, value in parts if f == 4]
        name = next(v.decode() for f, v in parts if f == 1)
        for f, feature in parts:
            if f != 2: continue
            fields = dict(mvt.fields(feature))
            tags = mvt.packed(fields.get(2, b""))
            result.setdefault(name, {})[fields[1]] = {keys[k]: values[v] for k, v in zip(tags[::2], tags[1::2])}
    return result


class OverlayArchive(unittest.TestCase):
    def test_tiles_carry_the_routes_of_each_zoom_and_the_access_details(self):
        from pmtiles.reader import MmapSource, Reader
        from pmtiles.tile import zxy_to_tileid
        route = {"kind": "cycling", "symbol": "", "symbol_text": ""}
        routes = {1: {**route, "id": 1, "name": "EuroVelo 6", "network": "icn", "rank": 4, "ref": "EV6", "website": "https://ev.example"},
                  2: {**route, "id": 2, "name": "", "network": "lcn", "rank": 1, "ref": "L1", "website": None}}
        access = {"conditional": 0, "cycling_status": "push", "walking_status": "", "name": "Steg", "ref": "",
                  "riding": [False, False], "walking": [True, True], "pushing": [True, True], "tags": {"bicycle": "dismount"}}
        with tempfile.TemporaryDirectory() as directory:
            target, base = Path(directory) / "overlays.pmtiles", Path(directory) / "basemap.pmtiles"
            # Two ways of both routes meet at one node, a path and a main road; a third way carries only the local route.
            index(Path(directory) / "overlays.sqlite", routes,
                  [(1, 10, [(7.85, 47.95), (7.852, 47.95)]), (2, 11, [(7.852, 47.95), (7.854, 47.951)]),
                   (3, 12, [(7.86, 47.96), (7.861, 47.96)]), (4, 13, [(7.854, 47.951), (7.856, 47.952)])],
                  {1: {"rank": 4, "ref": "EV6", "road": "", "routes": [1, 2]}, 2: access,
                   3: {"rank": 1, "ref": "L1", "road": "", "routes": [2]}, 4: {"rank": 4, "ref": "EV6", "road": "major", "routes": [1, 2]}},
                  [("cycling", 6, 6, 1, 1), ("cycling", 6, 6, 2, 4), ("access", 15, None, 3, 2), ("cycling", 11, 11, 4, 3)])
            basemap(base)
            overlays.derive(Path(directory) / "overlays.sqlite", base, target, "© OpenStreetMap contributors")
            with target.open("rb") as stream:
                reader = Reader(MmapSource(stream))
                metadata = reader.metadata()
                tile = lambda z: layers(reader.get(z, *(int(v * (1 << z)) for v in overlays.coordinates(blob([(7.85, 47.95)])))))
                low, high = tile(6), tile(14)
                roads = {zoom: sorted(tags.get("road", "") for tags in tile(zoom)["cycling"].values() if tags["rank"] == 4) for zoom in (11, 12)}
        self.assertEqual(metadata["routing_package"], "a" * 64)
        # One line draws both ways at zoom 6, and it names only the route that zoom draws.
        self.assertEqual(low["cycling"], {10: {"rank": 4, "ref": "EV6", "routes": "[1]"}})
        self.assertEqual(low["routes"], {1: {"kind": "cycling", "name": "EuroVelo 6", "network": "icn", "rank": 4, "ref": "EV6",
                                             "website": "https://ev.example"}})
        # From the zoom of the bands, the line on the main road is its own line and names the class of the road.
        self.assertEqual(roads, {11: [""], 12: ["", "major"]})
        self.assertEqual(high["cycling"][10], {"rank": 4, "ref": "EV6", "routes": "[1, 2]"})
        self.assertEqual(high["cycling"][11], {"rank": 4, "ref": "EV6", "routes": "[1, 2]", "road": "major"})
        self.assertEqual(high["routes"][2], {"kind": "cycling", "network": "lcn", "rank": 1, "ref": "L1"})
        self.assertEqual(high["access"][12], {**access, "riding": "[false,false]", "walking": "[true,true]", "pushing": "[true,true]",
                                              "tags": '{"bicycle":"dismount"}', "cycling_minzoom": 15})
        self.assertEqual(set(low), {"cycling", "routes"})

    def test_the_deepest_lines_have_the_points_of_the_basemap_road_under_them(self):
        from pmtiles.reader import MmapSource, Reader
        tile = tuple(map(int, geo.mercator(7.85, 47.95, 14)))
        # The point of a tile unit, from the corner of its tile at zoom 14 + 12.
        place = lambda x, y: tuple(geo.tile_bounds(26, tile[0] * mvt.EXTENT + x, tile[1] * mvt.EXTENT + y)[::3])
        # The basemap drops the route's points before the corner, up to 2.6 units beside its line, though a crossing road
        # keeps a point there. It rounds the corner a unit east of the route's rounding, and drops the point where the
        # route turns onto a side road. Past the side road the route keeps its own points.
        route = [(1000, 1000), (1500, 1498), (1501, 1499), (1700, 1703), (2000, 2000), (2500, 2002), (3000, 2000),
                 (3000, 2500), (3000, 3000), (3002, 3250), (3000, 3500)]
        road, crossing = [(1000, 1000), (2001, 2000), (4000, 2000)], [(1000, 2000), (1500, 1498), (2000, 1000)]
        side = [(3000, 2000), (3000, 3000)]
        with tempfile.TemporaryDirectory() as directory:
            target, base = Path(directory) / "overlays.pmtiles", Path(directory) / "basemap.pmtiles"
            index(Path(directory) / "overlays.sqlite", {1: {"id": 1, "kind": "cycling", "rank": 4, "ref": "EV6", "symbol": ""}},
                  [(1, 10, [place(*point) for point in route])], {1: {"rank": 4, "ref": "EV6", "road": "", "routes": [1]}},
                  [("cycling", 14, 14, 1, 1)])
            basemap(base, tile, [road, crossing, side])
            overlays.derive(Path(directory) / "overlays.sqlite", base, target, "© OpenStreetMap contributors")
            with target.open("rb") as stream:
                self.assertEqual(list(mvt.lines(gzip.decompress(Reader(MmapSource(stream)).get(14, *tile)), "cycling")),
                                 [[(1000, 1000), (2001, 2000), (3000, 2000), (3000, 3000), (3002, 3250), (3000, 3500)]])

    def test_a_tile_joins_the_lines_of_its_block_and_a_low_tile_those_of_the_blocks_under_and_around_it(self):
        from pmtiles.reader import MmapSource, Reader
        # A block of zoom 9 ends at 7.734375° E. One route goes on through three ways; only the middle one is near the
        # edge, so each block has two of them. The tile of zoom 6 ends at 11.25° E, and a way of the route lies in
        # the block beyond it, within the tile's buffer.
        edge, lat = 7.734375, 47.95
        route = {"id": 1, "kind": "cycling", "network": "icn", "rank": 4, "ref": "EV6", "symbol": ""}
        with tempfile.TemporaryDirectory() as directory:
            target, base = Path(directory) / "overlays.pmtiles", Path(directory) / "basemap.pmtiles"
            index(Path(directory) / "overlays.sqlite", {1: route},
                  [(1, 10, [(7.70, lat), (edge - 0.03, lat)]), (2, 11, [(edge - 0.03, lat), (edge + 0.03, lat)]),
                   (3, 12, [(edge + 0.03, lat), (7.80, lat)]), (4, 13, [(11.28, lat), (11.29, lat)])],
                  {1: {"rank": 4, "ref": "EV6", "road": "", "routes": [1]}}, [("cycling", 6, 6, g, 1) for g in range(1, 5)])
            basemap(base)
            overlays.derive(Path(directory) / "overlays.sqlite", base, target, "© OpenStreetMap contributors")
            with target.open("rb") as stream:
                reader = Reader(MmapSource(stream))
                tile = lambda z, lon: layers(reader.get(z, *(int(v * (1 << z)) for v in overlays.coordinates(blob([(lon, lat)])))))
                found = {(z, lon): tile(z, lon) for z, lon in ((6, 7.7), (8, 7.7), (9, 7.7), (9, 7.8), (14, 7.79))}
                clustered = reader.header()["clustered"]
        tags = {"rank": 4, "ref": "EV6", "routes": "[1]"}
        # Each block joins only its own rows, so the line of the east block starts at way 11. Below zoom 9 a tile joins the
        # rows of both blocks, and takes the way of the ring.
        self.assertEqual({key: layer["cycling"] for key, layer in found.items()},
                         {(6, 7.7): {10: tags, 13: tags}, (8, 7.7): {10: tags}, (9, 7.7): {10: tags}, (9, 7.8): {11: tags},
                          (14, 7.79): {11: tags}})
        self.assertEqual(found[9, 7.8]["routes"], {1: {"kind": "cycling", "network": "icn", "rank": 4, "ref": "EV6"}})
        self.assertTrue(clustered)


if __name__ == "__main__":
    unittest.main()
