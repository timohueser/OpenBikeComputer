"""Map grid steps preserve tile bytes and publish only packed objects."""

import gzip
import hashlib
import io
import json
from pathlib import Path
import sqlite3
import tempfile
import unittest
from unittest.mock import patch

import numpy as np
from PIL import Image
from pmtiles.reader import MmapSource, Reader, all_tiles
from pmtiles.tile import Compression, TileType, zxy_to_tileid
from pmtiles.writer import write

from tools import planner_grid_maps as grid, planner_offline as offline, planner_runtime as runtime, planner_verify
from tools.planner_geo import tile_bounds


BOUNDS = [-180, -85, 180, 85]


class MapGrid(unittest.TestCase):
    def request(self, root, source, kind):
        output = root / "output"
        output.mkdir()
        return {"output": str(output), "metrics": str(root / "metrics.json"),
                "layers": {f"planner/{kind}": {source.name: str(source)}},
                "options": {"kind": kind, "bounds": BOUNDS}}

    def files(self, request):
        output = Path(request["output"])
        index = json.loads((output / "index.json").read_bytes())
        for entry in index["files"].values():
            offline.verify(output / "objects" / entry["transport"]["sha256"], entry["transport"])
        self.assertEqual(set(path.name for path in output.iterdir()), {"objects", "index.json", "named"})
        # A client finds the block indexes of the packs and the TileJSON, as it is, by name.
        named = {path.relative_to(output / "named").as_posix(): path.read_bytes()
                 for path in (output / "named").rglob("*") if path.is_file()}
        self.assertEqual(named, {**runtime.block_indexes(index["files"]),
                                 f"maps/{index['kind']}.json": runtime.encoded(index["metadata"])})
        return output, index

    def source(self, root, kind, tiles, tile_type=TileType.MVT, east=180, **metadata):
        archive = root / f"{kind}.pmtiles"
        with write(archive) as writer:
            for tile, data in sorted(tiles.items(), key=lambda item: zxy_to_tileid(*item[0])):
                writer.write_tile(zxy_to_tileid(*tile), data)
            writer.finalize({"tile_type": tile_type, "tile_compression": Compression.NONE,
                             "min_lon_e7": -1800000000, "min_lat_e7": -850000000,
                             "max_lon_e7": east * 10000000, "max_lat_e7": 850000000,
                             "center_zoom": 0, "center_lon_e7": (east - 180) * 5000000, "center_lat_e7": 0},
                            {"attribution": "test credit", "vector_layers": [{"id": "roads", "fields": {}}], **metadata})
        return archive

    def packs(self, output, index):
        """The tiles of each pack, by pack name."""
        packs = {}
        for name, entry in index["files"].items():
            if not name.endswith(".pmtiles"): continue
            self.assertEqual(entry["transport"]["encoding"], "identity")
            with (output / "objects" / entry["transport"]["sha256"]).open("rb") as stream:
                read = MmapSource(stream)
                packs[name] = dict(all_tiles(read))
        return packs

    def test_tiles_share_the_pack_of_their_base_square_and_keep_every_source_byte(self):
        tiles = {(0, 0, 0): b"world", (8, 5, 10): b"region", (12, 10, 20): b"town", (14, 41, 81): b"road", (14, 48, 81): b"next"}
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            archive = self.source(root, "basemap", tiles)
            request = self.request(root, archive, "basemap")
            grid.step(request)
            output, index = self.files(request)
            self.assertEqual(index["source"], offline.item(archive))
            self.assertNotIn("map_zoom", index)
            self.assertEqual(self.packs(output, index), {
                "maps/tiles/basemap/0-0-0.pmtiles": {(0, 0, 0): b"world"},
                "maps/tiles/basemap/7-2-5.pmtiles": {(8, 5, 10): b"region"},
                "maps/tiles/basemap/9-1-2.pmtiles": {(12, 10, 20): b"town", (14, 41, 81): b"road", (14, 48, 81): b"next"}})
            entry = index["files"]["maps/basemap.json"]
            data = (output / "objects" / entry["transport"]["sha256"]).read_bytes()
            if entry["transport"]["encoding"] == "gzip":
                data = gzip.decompress(data)
            self.assertEqual(json.loads(data), index["metadata"])
            self.assertEqual(index["metadata"]["bounds"], BOUNDS)

    def test_overlays_name_the_directory_of_the_route_package(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            archive = self.source(root, "overlays", {(6, 33, 22): b"routes"}, routing_package="a" * 64)
            for directory, same in (("a" * 64, True), ("b" * 64, False)):
                (root / "index.json").write_text(json.dumps({"files": {"routing/directory.bin": {"sha256": directory}}}))
                request = self.request(root, archive, "overlays")
                request["layers"]["planner/routing/cells/grid"] = {"index.json": str(root / "index.json")}
                if same:
                    grid.step(request)
                    self.assertEqual(self.files(request)[1]["metadata"]["routing_package"], directory)
                    Path(request["output"]).rename(root / "first")
                else:
                    with self.assertRaisesRegex(ValueError, "another routing package"):
                        grid.step(request)

    def test_tiles_in_any_order_give_each_pack_in_tile_order(self):
        # Terrain MBTiles gives its tiles in the order it stores them.
        tiles = {(14, 48, 81): b"next", (12, 10, 20): b"town", (14, 41, 81): b"road", (9, 1, 2): b"square"}
        header = {"tile_type": TileType.MVT, "tile_compression": Compression.NONE, "min_lon_e7": 0, "min_lat_e7": 0,
                  "max_lon_e7": 0, "max_lat_e7": 0, "center_zoom": 0, "center_lon_e7": 0, "center_lat_e7": 0}
        with tempfile.TemporaryDirectory() as temporary:
            packs = Path(temporary)
            self.assertEqual(grid.map_tiles(iter(tiles.items()), header, {}, packs, False), (9, 14))
            self.assertEqual([path.name for path in packs.iterdir()], ["9-1-2.pmtiles"])
            with (packs / "9-1-2.pmtiles").open("rb") as stream:
                read = MmapSource(stream)
                self.assertTrue(Reader(read).header()["clustered"])
                self.assertEqual(list(all_tiles(read)), sorted(tiles.items(), key=lambda item: zxy_to_tileid(*item[0])))

    def test_a_pack_over_the_limit_keeps_its_own_tile_and_its_children_take_the_deeper_tiles(self):
        tiles = {(9, 1, 2): b"a" * 1000, (10, 2, 4): b"b" * 1000, (10, 3, 5): b"c" * 1000, (11, 6, 10): b"d" * 1000}
        with tempfile.TemporaryDirectory() as temporary, patch.dict(grid.SPLIT_BYTES, {9: 3000}):
            root = Path(temporary)
            request = self.request(root, self.source(root, "basemap", tiles), "basemap")
            grid.step(request)
            self.assertEqual(self.packs(*self.files(request)), {
                "maps/tiles/basemap/9-1-2.pmtiles": {(9, 1, 2): b"a" * 1000},
                "maps/tiles/basemap/10-2-4.pmtiles": {(10, 2, 4): b"b" * 1000},
                "maps/tiles/basemap/10-3-5.pmtiles": {(10, 3, 5): b"c" * 1000, (11, 6, 10): b"d" * 1000}})

    def test_the_low_zooms_split_at_their_own_size_and_a_pack_of_one_tile_stays_whole(self):
        tiles = {(0, 0, 0): b"a" * 1000, (1, 1, 0): b"b" * 1000, (2, 2, 1): b"c" * 5000,
                 (7, 1, 1): b"f" * 2000, (8, 2, 2): b"g" * 2000, (9, 1, 2): b"d" * 5000, (10, 2, 4): b"e" * 5000}
        with tempfile.TemporaryDirectory() as temporary, patch.dict(grid.SPLIT_BYTES, {0: 3000, 7: 3000}):
            root = Path(temporary)
            request = self.request(root, self.source(root, "basemap", tiles), "basemap")
            grid.step(request)
            self.assertEqual(self.packs(*self.files(request)), {
                "maps/tiles/basemap/0-0-0.pmtiles": {(0, 0, 0): b"a" * 1000},
                "maps/tiles/basemap/1-1-0.pmtiles": {(1, 1, 0): b"b" * 1000},
                "maps/tiles/basemap/2-2-1.pmtiles": {(2, 2, 1): b"c" * 5000},
                "maps/tiles/basemap/7-1-1.pmtiles": {(7, 1, 1): b"f" * 2000},
                "maps/tiles/basemap/8-2-2.pmtiles": {(8, 2, 2): b"g" * 2000},
                "maps/tiles/basemap/9-1-2.pmtiles": {(9, 1, 2): b"d" * 5000, (10, 2, 4): b"e" * 5000}})

    def test_a_pack_has_the_bytes_of_its_tiles_whatever_its_layer_says_of_itself(self):
        tiles = {(0, 0, 0): b"world", (12, 10, 20): b"town"}
        cases = [("places", "osm_sha256", {}), ("overlays", "routing_package", {}),
                 ("snow-seasons", "first_season", {"snow_format": 1, "seasons": 2})]
        for kind, key, kept in cases:
            with self.subTest(kind=kind), tempfile.TemporaryDirectory() as temporary:
                indexes = []
                for value, east in (("a" * 64, 180), ("b" * 64, 10)):
                    root = Path(temporary) / value
                    root.mkdir()
                    archive = self.source(root, kind, tiles, east=east, snow_format=1, seasons=2, **{key: value})
                    (root / "index.json").write_text(json.dumps({"files": {"routing/directory.bin": {"sha256": value}}}))
                    request = self.request(root, archive, kind)
                    request["layers"]["planner/routing/cells/grid"] = {"index.json": str(root / "index.json")}
                    grid.step(request)
                    output, index = self.files(request)
                    self.assertEqual(index["metadata"][key], value)
                    indexes.append({name: entry for name, entry in index["files"].items() if name.endswith(".pmtiles")})
                self.assertEqual(indexes[0], indexes[1])
                self.assertEqual(set(indexes[0]), {f"maps/tiles/{kind}/{name}.pmtiles" for name in ("0-0-0", "9-1-2")})
                with (output / "objects" / indexes[0][f"maps/tiles/{kind}/9-1-2.pmtiles"]["sha256"]).open("rb") as stream:
                    reader = Reader(MmapSource(stream))
                    header = reader.header()
                    self.assertEqual(reader.metadata(), kept)
                    self.assertEqual((header["min_zoom"], header["max_zoom"]), (12, 12))
                    self.assertEqual([header[f"{edge}_e7"] for edge in ("min_lon", "min_lat", "max_lon", "max_lat")],
                                     [round(degrees * 1e7) for degrees in tile_bounds(9, 1, 2)])

    def test_a_zoom_13_terrain_pack_over_the_limit_has_no_parent_file_and_one_large_tile_fails(self):
        def noise(seed):
            pixels = np.random.default_rng(seed).integers(0, 256, (32, 32, 4), dtype=np.uint8)
            pixels[..., 3] = 255
            image = io.BytesIO()
            Image.fromarray(pixels, "RGBA").save(image, format="WEBP", lossless=True)
            return image.getvalue()

        tiles = {(13, 4001, 2801): noise(1), (13, 4009, 2801): noise(2)}
        for limit, packs in [(len(tiles[13, 4001, 2801]) * 3 // 2, {"13/10-500-350", "13/10-501-350"}), (1000, None)]:
            with (self.subTest(limit=limit), tempfile.TemporaryDirectory() as temporary,
                  patch.object(grid, "PACK_BYTES", limit), patch.dict(grid.SPLIT_BYTES, {9: limit})):
                root = Path(temporary)
                request = self.request(root, self.source(root, "terrain", tiles, TileType.WEBP, source_sha256="[]"), "terrain")
                if packs is None:
                    with self.assertRaisesRegex(ValueError, "one tile"):
                        grid.step(request)
                    continue
                grid.step(request)
                _, index = self.files(request)
                self.assertEqual(set(index["files"]), {"maps/terrain.json", *(f"maps/tiles/terrain/{name}.pmtiles" for name in packs)})

    def test_terrain_keeps_its_pixels_in_fewer_bytes_and_zoom_13_in_its_own_archives(self):
        heights = (np.arange(64 * 64).reshape(64, 64) * 37 % 9973).astype(np.int64) + 32768 * 256
        rgba = np.stack([heights >> 16, heights >> 8 & 255, heights & 255, np.full_like(heights, 255)], -1)
        rgba[0, 0] = (128, 0, 0, 0)
        image = io.BytesIO()
        Image.fromarray(rgba.astype(np.uint8), "RGBA").save(image, format="WEBP", lossless=True, method=0, exact=True)
        data = image.getvalue()
        tiles = {(12, 2000, 1400): "9-250-175", (13, 4001, 2801): "13/9-250-175"}
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            archive = root / "terrain.mbtiles"
            with sqlite3.connect(archive) as db:
                db.executescript("CREATE TABLE metadata(name TEXT, value TEXT);"
                                 "CREATE TABLE tiles(zoom_level INTEGER, tile_column INTEGER, tile_row INTEGER, tile_data BLOB);")
                db.executemany("INSERT INTO metadata VALUES (?,?)", [("format", "webp"), ("name", "Terrain"),
                    ("bounds", "-180,-85,180,85"), ("minzoom", "0"), ("maxzoom", "13"), ("source_sha256", "[]")])
                db.executemany("INSERT INTO tiles VALUES (?,?,?,?)", [(z, x, (1 << z) - 1 - y, data) for z, x, y in tiles])
            request = self.request(root, archive, "terrain")
            grid.step(request)
            output, index = self.files(request)
            self.assertEqual(set(index["files"]), {"maps/terrain.json", *(f"maps/tiles/terrain/{name}.pmtiles" for name in tiles.values())})
            self.assertEqual((index["metadata"]["maxzoom"], index["metadata"]["trailview_maxzoom"]), (12, 13))
            for tile, name in tiles.items():
                path = output / "objects" / index["files"][f"maps/tiles/terrain/{name}.pmtiles"]["transport"]["sha256"]
                planner_verify.archive(path, "terrain")
                with path.open("rb") as stream:
                    read = MmapSource(stream)
                    (found, encoded), = all_tiles(read)
                    self.assertEqual(Reader(read).header()["tile_compression"], Compression.NONE)
                self.assertEqual(found, tile)
                self.assertLess(len(encoded), len(data))
                self.assertEqual(np.asarray(Image.open(io.BytesIO(encoded)).convert("RGBA")).tolist(), rgba.tolist())
            with self.assertRaisesRegex(ValueError, 'tile format'):
                planner_verify.archive(path, "basemap")

    def test_trailview_archives_verify_as_their_raster_tiles(self):
        def tile(format, size=512, **options):
            image = io.BytesIO()
            Image.new("RGBA", (size, size), (90, 120, 60, 200)).save(image, format=format, **options)
            return image.getvalue()

        webp, avif, ndvi = tile("WEBP", lossless=True), tile("AVIF"), tile("WEBP", 256, lossless=True)
        for kind, tile_type, data, ok in [("trailview-ground", TileType.WEBP, webp, True),
                                          ("trailview-colour-q1", TileType.UNKNOWN, ndvi + avif, True),
                                          ("trailview-colour-q1", TileType.UNKNOWN, ndvi + webp, True),
                                          ("trailview-colour-q1", TileType.UNKNOWN, webp + ndvi, False),
                                          ("snow", TileType.WEBP, webp, True),
                                          ("snow", TileType.WEBP, ndvi, False),
                                          ("snow-levels", TileType.WEBP, webp * 4, True),
                                          ("snow-levels", TileType.WEBP, webp * 3, False),
                                          ("trailview-ground", TileType.AVIF, avif, False)]:
            with self.subTest(kind=kind, tile_type=tile_type, ok=ok), tempfile.TemporaryDirectory() as temporary:
                path = Path(temporary) / "archive.pmtiles"
                with write(path) as writer:
                    writer.write_tile(zxy_to_tileid(9, 0, 0), data)
                    writer.finalize({"tile_type": tile_type, "tile_compression": Compression.NONE, "min_zoom": 9, "max_zoom": 9},
                                    {"trailview-ground": {"trailview_format": 3},
                                     "trailview-colour-q1": {"trailview_format": 2}}.get(kind, {"snow_format": 1}))
                if ok:
                    planner_verify.archive(path, kind)
                else:
                    with self.assertRaisesRegex(ValueError, "tile (format|size)"):
                        planner_verify.archive(path, kind)

    def test_valid_feature_bytes_require_a_supported_archive_version(self):
        with tempfile.TemporaryDirectory() as temporary:
            for version in (None, 5, 7, 6):
                with self.subTest(version=version):
                    metadata = {} if version is None else {"features_format": version}
                    path = self.source(Path(temporary), "trailview-features", {(0, 0, 0): b"\x00\x00"},
                                       TileType.UNKNOWN, **metadata)
                    if version == 6:
                        planner_verify.archive(path, "trailview-features")
                    else:
                        with self.assertRaisesRegex(ValueError, "features_format"):
                            planner_verify.archive(path, "trailview-features")

    def test_trailview_feature_tiles_decode_as_the_shared_vectors(self):
        vectors = Path(__file__).resolve().parents[2] / "specs/vectors"
        decoded = json.loads((vectors / "trailview-features.json").read_text())
        self.assertEqual(planner_verify.features((vectors / "trailview-features.bin").read_bytes()), decoded)
        self.assertEqual(planner_verify.features(b"\x00\x00"), [])
        with self.assertRaisesRegex(ValueError, "bytes after"):
            planner_verify.features((vectors / "trailview-features.bin").read_bytes() + b"\x00")

    def test_changed_binary_archives_check_the_decoded_consumer_layouts(self):
        for kind, zoom, size, metadata in [('snow-seasons', 8, 2 * 2 * 64 * 64, {'snow_format': 1, 'seasons': 2}),
                                         ('climate', 8, 183552, {'years': 10}),
                                         ('climate', 9, 252096, {'years': 10})]:
            with self.subTest(kind=kind, zoom=zoom), tempfile.TemporaryDirectory() as temporary:
                path = Path(temporary) / 'archive.pmtiles'
                for length in (0, size - 1, size):
                    with write(path) as writer:
                        writer.write_tile(zxy_to_tileid(zoom, 0, 0), gzip.compress(bytes(length)))
                        writer.finalize({'tile_type': TileType.UNKNOWN, 'tile_compression': Compression.GZIP}, metadata)
                    if length == size:
                        planner_verify.archive(path, kind)
                    else:
                        with self.assertRaisesRegex(ValueError, 'tile size'):
                            planner_verify.archive(path, kind)

    def test_terrain_join_keeps_distant_packs_and_drops_removed_coverage(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)

            def part(name, tile, height):
                folder = root / name
                folder.mkdir()
                data = io.BytesIO()
                Image.new("RGB", (8, 8), (1, 2, height)).save(data, format="WEBP", lossless=True)
                source = self.source(folder, "terrain", {tile: data.getvalue()}, TileType.WEBP,
                                     source_sha256='["dem"]', attribution=name, terrain_credits=json.dumps([name]))
                request = self.request(folder, source, "terrain")
                grid.step(request)
                output, _ = self.files(request)
                return {p.relative_to(output).as_posix(): str(p) for p in output.rglob("*") if p.is_file()}

            def join(name, **parts):
                output = root / name
                output.mkdir()
                request = {"options": {"kind": "terrain", "bounds": BOUNDS, "join": True},
                           "layers": {f"planner/terrain/packs/{k}": v for k, v in parts.items()},
                           "output": str(output), "metrics": str(root / "metrics.json")}
                grid.step(request)
                return self.files(request)[1]

            overview = part("overview", (0, 0, 0), 1)
            west = part("west", (13, 4095, 3100), 2)
            east = part("east", (9, 300, 190), 3)
            first = join("all", overview=overview, west=west, east=east)
            self.assertEqual(first["metadata"]["trailview_maxzoom"], 13)
            self.assertEqual(first["source_sha256"], ["dem"])
            self.assertEqual(first["metadata"]["source_sha256"], hashlib.sha256(b'["dem"]\n').hexdigest())
            with Path(west["objects/" + first["files"]["maps/tiles/terrain/13/9-255-193.pmtiles"]["sha256"]]).open("rb") as stream:
                self.assertEqual(Reader(MmapSource(stream)).metadata(), {})
            next_index = join("less", overview=overview, east=east)
            self.assertNotIn("trailview_maxzoom", next_index["metadata"])
            self.assertNotIn("west", next_index["metadata"]["attribution"])
            name = "maps/tiles/terrain/9-300-190.pmtiles"
            self.assertEqual(next_index["files"][name], first["files"][name])
            self.assertEqual(set(first["files"]) - set(next_index["files"]), {"maps/tiles/terrain/13/9-255-193.pmtiles"})
            with self.assertRaisesRegex(ValueError, "Two terrain parts"):
                join("duplicate", overview=overview, east=east, other=east)

    def test_empty_terrain_has_metadata_and_no_tile_archives(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            archive = root / "terrain.mbtiles"
            with sqlite3.connect(archive) as db:
                db.executescript("CREATE TABLE metadata(name TEXT, value TEXT);"
                                 "CREATE TABLE tiles(zoom_level INTEGER, tile_column INTEGER, tile_row INTEGER, tile_data BLOB);")
                db.executemany("INSERT INTO metadata VALUES (?,?)", [("format", "webp"),
                    ("minzoom", "6"), ("maxzoom", "14"), ("attribution", "test terrain credit"), ("source_sha256", "[]")])
            request = self.request(root, archive, "terrain")
            grid.step(request)
            _, index = self.files(request)
            self.assertEqual(set(index["files"]), {"maps/terrain.json"})
            self.assertEqual(index["metadata"]["minzoom"], 6)
            self.assertEqual(index["metadata"]["maxzoom"], 14)
            self.assertEqual(index["metadata"]["attribution"], "test terrain credit")
            self.assertEqual(index["source"], offline.item(archive))


if __name__ == "__main__":
    unittest.main()
