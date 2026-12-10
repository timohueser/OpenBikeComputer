"""A map archive keeps the tiles of its bounds and every selected vector byte or terrain pixel."""

import io
import math
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from tools import planner_map_archive as archive


class PlannerMaps(unittest.TestCase):
    def test_tile_boundary_has_no_extra_intersecting_tile(self):
        latitude = lambda y: math.degrees(math.atan(math.sinh(math.pi * (1 - 2 * y / 16))))
        self.assertEqual(archive.tile_window([0, latitude(8), 22.5, latitude(7)], 4), (8, 7, 9, 8))

    def test_archive_roundtrip_preserves_transparent_rgb_and_deduplicated_vector_tiles(self):
        from PIL import Image
        from pmtiles.reader import Reader
        from pmtiles.tile import Compression, TileType, zxy_to_tileid
        from pmtiles.writer import write
        rgba = bytes([128, 0, 0, 0, 128, 1, 255, 255, 127, 254, 1, 127, 255, 255, 255, 0])
        image = Image.frombytes("RGBA", (2, 2), rgba)
        data = io.BytesIO()
        image.save(data, format="WEBP", lossless=True, exact=True)
        encoded, exact = archive.lossless(data.getvalue())
        self.assertEqual(exact[8:], rgba)
        self.assertEqual(archive.pixels(encoded)[8:], rgba)
        with tempfile.TemporaryDirectory() as temporary:
            for terrain, payload in [(True, data.getvalue()), (False, b"vector payload")]:
                source, target = Path(temporary) / f"{terrain}-source.pmtiles", Path(temporary) / f"{terrain}-target.pmtiles"
                header = {"tile_type": TileType.WEBP if terrain else TileType.MVT,
                          "tile_compression": Compression.NONE,
                          "min_lon_e7": -1800000000, "min_lat_e7": -850000000,
                          "max_lon_e7": 1800000000, "max_lat_e7": 850000000,
                          "center_zoom": 0, "center_lon_e7": 0, "center_lat_e7": 0}
                with write(source) as writer:
                    for zxy in [(0, 0, 0), (1, 0, 0), (1, 1, 0)]:
                        writer.write_tile(zxy_to_tileid(*zxy), payload)
                    writer.finalize(header, {"attribution": "Test source"})
                result = archive.extract(source, target, [1, 1, 2, 2], terrain=terrain)
                self.assertEqual(result["verified_tiles"], 2)
                self.assertEqual(result["output_bytes"], target.stat().st_size)
                content = target.read_bytes()
                reader = Reader(lambda offset, length: content[offset:offset + length])
                self.assertEqual(reader.metadata(), {"attribution": "Test source"})
                actual = reader.get(1, 1, 0)
                self.assertEqual(archive.pixels(actual) if terrain else actual,
                                 archive.pixels(payload) if terrain else payload)
                with self.assertRaisesRegex(ValueError, "already exists"):
                    archive.extract(source, target, [1, 1, 2, 2], terrain=terrain)
                copied = Path(temporary) / f"{terrain}-copied.pmtiles"
                with patch.object(archive, "lossless", side_effect=AssertionError("Tile was recompressed")):
                    copy = archive.extract(source, copied, [1, 1, 2, 2], terrain=terrain, recompress=False)
                self.assertEqual(copy["content_sha256"], result["content_sha256"])


if __name__ == "__main__":
    unittest.main()
