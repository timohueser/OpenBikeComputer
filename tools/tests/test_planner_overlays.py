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


def index(path, routes, geometries, attributes, features):
    """An overlay index with the rows of each table."""
    with sqlite3.connect(path) as db:
        db.executescript("""CREATE TABLE metadata(package TEXT, coverage TEXT); CREATE TABLE routes(id INTEGER PRIMARY KEY, properties TEXT);
            CREATE TABLE geometries(id INTEGER PRIMARY KEY, way INTEGER, points INTEGER, coordinates BLOB);
            CREATE TABLE attributes(id INTEGER PRIMARY KEY, properties TEXT);
            CREATE TABLE features(id INTEGER PRIMARY KEY, kind TEXT, cycling_minzoom REAL, walking_minzoom REAL, geometry INTEGER, attributes INTEGER);""")
        db.execute("INSERT INTO metadata VALUES (?, ?)", ("a" * 64, "[7.8,47.9,7.9,48.0]"))
        db.executemany("INSERT INTO routes VALUES (?, ?)", [(k, json.dumps(v)) for k, v in routes.items()])
        db.executemany("INSERT INTO geometries VALUES (?, ?, ?, ?)", [(i, way, len(points), blob(points)) for i, way, points in geometries])
        db.executemany("INSERT INTO attributes VALUES (?, ?)", [(k, json.dumps(v)) for k, v in attributes.items()])
        db.executemany("INSERT INTO features(kind, cycling_minzoom, walking_minzoom, geometry, attributes) VALUES (?, ?, ?, ?, ?)", features)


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


if __name__ == "__main__":
    unittest.main()
