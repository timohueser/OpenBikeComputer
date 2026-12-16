import gzip
import io
import json
from pathlib import Path
import sqlite3
import tempfile
import unittest
from unittest.mock import patch

import numpy as np
from PIL import Image

from tools import planner_contours as lines, planner_grid_offline, planner_mvt as mvt, planner_relief as relief, planner_verify


class Relief(unittest.TestCase):
    def test_intervals_and_shared_edge(self):
        def read(z, x, y):
            return np.indices((512, 512), dtype=np.float32)[0] + y * 512 - 220

        def tile(x, z):
            heights = relief.padded(read, z, x, 0)
            data = gzip.decompress(lines.contours(heights[1:-1, 1:-1], z))
            layer = list(mvt.fields(dict(mvt.fields(data))[3]))
            levels = [v if n == 5 else (v >> 1) ^ -(v & 1) for i, b in layer if i == 4 for n, v in mvt.fields(b)]
            return levels, dict(layer)[5], list(mvt.lines(data, "contours"))

        self.assertEqual(tile(0, 10)[0], [-200, 0, 200])
        self.assertEqual(tile(0, 11)[0], [-200, -100, 0, 100, 200])
        levels, width, left = tile(0, 12)
        _, _, right = tile(1, 12)
        self.assertEqual(levels, list(range(-220, 300, 20)))
        self.assertEqual({y for _, y in left[0]}, {8}, "-220 m runs through the centres of the first pixel row")
        edge = [y for line in left for x, y in line if x == width]
        self.assertEqual(len(edge), len(levels))
        self.assertEqual(edge, [y for line in right for x, y in line if x == 0])
        self.assertTrue(all(min(x for x, _ in line) < 0 and max(x for x, _ in line) > width for line in left))

    def test_restore_detail_and_check_the_buffer_after_rounding(self):
        paths = [np.array(points, float) for points in [[(100, 100), (150, 104), (200, 100)], [(140, 100), (160, 100)]]]
        protected = lines.protect(paths, np.array([20, 40]), 5)
        self.assertEqual(len(protected[0].coords), 3)
        self.assertTrue(protected[0].disjoint(protected[1]))
        buffer = [np.array([(-20.4, 200), (-20.4, 300)]), np.array([(-19.6, 200), (-19.6, 300)])]
        with self.assertRaises(lines.ContourPrecisionError):
            lines.protect(buffer, np.array([20, 40]), 5)

    def test_midpoints_add_no_summit_or_hollow_and_reach_missing_data(self):
        fine = lines.doubled(np.array([0, 100, 0, 0, 100, 0], float))
        self.assertEqual(fine[::2].tolist(), [100, 0, 0, 100])
        self.assertEqual(fine.min(), 0)
        self.assertEqual(lines.doubled(np.array([np.nan, 0, 100, 100]))[1], 50)

    def test_keep_rings_open_and_lines_apart_from_themselves(self):
        ring = np.array([(100, 400), (130, 403), (160, 400), (130, 397), (100, 400)], float)
        hairpin = np.array([(100, 100), (150, 96), (200, 100), (200, 108), (150, 98), (100, 108)], float)
        speck = np.array([(500.2, 500.2), (500.6, 500.4), (500.4, 500.0), (500.2, 500.2)])
        protected = lines.protect([ring, hairpin, speck], np.array([20, 20, 20]), 5)
        self.assertEqual(len(protected[0].coords), 5)
        self.assertEqual(len(protected[1].coords), 6)
        self.assertTrue(protected[1].is_simple)
        self.assertTrue(protected[2].is_empty)

    def test_cliff_crossings_match(self):
        def read(z, x, y):
            heights = np.zeros((512, 512), np.float32)
            heights[255:] = np.clip(300 - (x * 512 + np.arange(512) - 512) / 2, 144, 300)
            return heights

        def crossings(x):
            heights = relief.padded(read, 12, x, 0)
            data = gzip.decompress(lines.contours(heights[1:-1, 1:-1], 12))
            self.assertEqual(dict(mvt.fields(dict(mvt.fields(data))[3]))[5], 8192)
            def edge(at):
                return [y for line in mvt.lines(data, "contours") for u, y in line if u == at]
            return edge(0), edge(8192)

        left, middle, right = map(crossings, range(3))
        self.assertTrue(left[1])
        self.assertEqual(left[1], middle[0])
        self.assertEqual(middle[1], right[0])

    def test_unrepresentable_cliff_keeps_shade(self):
        heights = np.zeros((522, 522), np.float32)
        heights[257:] = 800
        with patch.object(relief, "padded", return_value=heights):
            with self.assertWarnsRegex(UserWarning, "Omitting contours at 12/0/0"):
                (_, image, contours), = relief.render(({}, [(12, 0, 0)]))
            self.assertTrue(image)
            self.assertIsNone(contours)

    def test_shade_uses_adjacent_heights_and_masks_unknown_ground(self):
        def read(z, x, y):
            return np.tile(np.arange(512, dtype=np.float32) + 512 * x, (512, 1)) * 10

        heights = relief.padded(read, 12, 0, 2048)
        shade = np.array(Image.open(io.BytesIO(relief.shade(heights, 12, 2048))))
        self.assertEqual(shade.shape, (384, 384, 3))
        self.assertTrue((shade[:, 0] == shade[:, -1]).all())
        self.assertGreater(shade.min(), 128)
        heights.fill(np.nan)
        self.assertIsNone(lines.contours(heights[1:-1, 1:-1], 12))
        self.assertEqual(Image.open(io.BytesIO(relief.shade(heights, 12, 2048))).getchannel("A").getextrema(), (0, 0))

    def test_detail_pack_uses_only_display_zooms_and_preserves_input(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            source = root / "terrain.mbtiles"
            rgb = np.arange(512, dtype=np.int32)[:, None] * 10 + 100000
            pixels = np.broadcast_to(np.stack((rgb >> 16, rgb >> 8, rgb), axis=-1), (512, 512, 3))
            data = io.BytesIO()
            Image.fromarray(pixels.astype("uint8")).save(data, "WEBP", lossless=True)
            db = sqlite3.connect(source)
            db.execute("CREATE TABLE tiles(zoom_level, tile_column, tile_row, tile_data)")
            db.executemany("INSERT INTO tiles VALUES(?,?,?,?)", [(z, 1 << (z-1), (1 << (z-1)) - 1, data.getvalue()) for z in range(9, 14)])
            db.commit()
            db.close()
            original = source.read_bytes()
            layer = {"planner/terrain/detail/64-64": {"terrain.mbtiles": source}}
            relief.step(dict(options=dict(square="64-64", areas=[[0, -0.01, 0.01, 0]]), layers=layer,
                             output=root, metrics=root / "metrics"))
            self.assertEqual(source.read_bytes(), original)
            self.assertEqual(json.loads((root / "metrics").read_bytes())["tiles"], 3)
            for kind in ("shade", "contours"):
                self.assertNotIn(kind, planner_grid_offline.PACKS)
                pack, = (root / kind / "objects").iterdir()
                planner_verify.archive(pack, kind, lambda data, name: self.assertTrue(list(mvt.lines(data, name))))
