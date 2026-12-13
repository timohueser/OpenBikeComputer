"""The colour tiles keep the rules of the prototype's bake: no snow in a quarter's colour, summer chroma
in winter shadow, and the alpha codes of specs/trailview-tiles.md; a block file of `colour` holds the
codes and the looks of specs/obc-data-producers.md."""

import io
import tempfile
import unittest
from pathlib import Path

import numpy as np
from PIL import Image

from tools import planner_geo as geo
from tools.trailview import colour, tiles
from tools.trailview.tests.test_ground import raster


def quarter(rgb, alpha, shape=(1, 1)):
    return np.broadcast_to(np.array([*rgb, alpha], np.uint8), (*shape, 4)).copy()


class ColourTest(unittest.TestCase):
    def test_a_snowy_texel_takes_the_previous_quarter_without_snow_and_the_snow_mark(self):
        green, brown = (60, 110, 40), (120, 100, 80)
        quarters = {1: quarter((250, 252, 255), 120), 2: quarter(brown, 160), 3: quarter(green, 220), 4: quarter((90, 80, 60), 140)}
        clean = colour.snow_free(quarters)
        self.assertEqual(clean[1][0, 0].tolist(), [90, 80, 60, colour.SNOW_MARK], "the fourth quarter is the one before the first")
        self.assertEqual(clean[3][0, 0].tolist(), [*green, 220])
        again = colour.snow_free(clean)
        self.assertTrue(all((again[q] == clean[q]).all() for q in clean))

    def test_a_dark_winter_texel_takes_the_summer_chroma_at_its_own_brightness(self):
        shape = (1, 1)
        seen = {q: (np.full((3, *shape), 0.1, np.float32), np.full(shape, 0.5, np.float32), np.ones(shape, bool)) for q in (2, 3, 4)}
        seen[3] = (np.array([0.04, 0.08, 0.02], np.float32).reshape(3, 1, 1), np.full(shape, 0.7, np.float32), np.ones(shape, bool))
        seen[1] = (np.full((3, *shape), 0.01, np.float32), np.full(shape, 0.3, np.float32), np.ones(shape, bool))
        texels = colour.texels(seen)
        summer = np.array([0.04, 0.08, 0.02])
        winter = (texels[1][0, 0, :3] / 255.0) ** 2.2
        np.testing.assert_allclose(winter, summer * 0.01 / summer.mean(), rtol=0.05)
        self.assertEqual(texels[3][0, 0, 3], 1 + round(1.7 / 2 * 254))

    def test_a_coarser_texel_is_snow_only_where_more_children_saw_snow_than_measured(self):
        children = {}
        for (dx, dy), alphas in {(0, 0): (100, 200, 1, 1), (1, 0): (1, 1, 1, 50), (0, 1): (0, 0, 0, 0)}.items():
            stack = np.zeros((4, tiles.TILE, tiles.TILE, 4), np.uint8)
            stack[..., :3] = 128
            stack[..., 0::2, 0::2, 3], stack[..., 0::2, 1::2, 3] = alphas[0], alphas[1]
            stack[..., 1::2, 0::2, 3], stack[..., 1::2, 1::2, 3] = alphas[2], alphas[3]
            children[dx, dy] = stack
        parent = colour.average(children)
        self.assertEqual(parent[0, 0, 0, 3], 150, "two measured against two with snow: the mean NDVI")
        self.assertEqual(parent[0, 0, tiles.TILE // 2, 3], colour.SNOW_MARK)
        self.assertEqual(parent[0, tiles.TILE // 2, 0, 3], 0)
        self.assertEqual(parent[0, 0, 0, :3].tolist(), [128, 128, 128])
        self.assertFalse(parent[:, tiles.TILE // 2:, tiles.TILE // 2:].any(), "a missing quadrant has no data")

    def test_a_coarser_texel_leaves_the_black_snow_filler_out_of_its_colour(self):
        # Each coarser texel has two glacier children, black as snow_free leaves them, and two of rock.
        texels = quarter((120, 115, 110), 141, (tiles.TILE, tiles.TILE))
        texels[:, 0::2] = [0, 0, 0, colour.SNOW_MARK]
        parent = colour.average({(0, 0): np.stack([texels] * 4)})
        self.assertEqual(parent[2, 0, 0].tolist(), [120, 115, 110, 141])

    def test_a_stored_ndvi_code_is_its_block_mean_in_steps_and_keeps_the_marks_and_the_sign(self):
        alpha = np.full((tiles.TILE, tiles.TILE), 200, np.uint8)
        alpha[0, :2], alpha[1, :2] = (100, 0), (110, colour.SNOW_MARK)
        alpha[2:4, 0:2], alpha[2:4, 2:4] = 127, 128
        stored = colour.stored_ndvi(alpha)
        self.assertEqual(stored[:2, :2].tolist(), [[106, 0], [106, colour.SNOW_MARK]], "the mean of 100 and 110 in steps of 4")
        self.assertLess(stored[2, 0], 128, "a negative NDVI stays negative")
        self.assertGreaterEqual(stored[2, 2], 128)
        self.assertEqual(stored[4, 4], 202)

    def test_a_stored_ndvi_code_stays_on_the_step_grid_at_its_edges(self):
        alpha = np.full((tiles.TILE, tiles.TILE), 255, np.uint8)
        alpha[0:2, 0:2], alpha[0:2, 2:4] = 2, 3
        stored = colour.stored_ndvi(alpha)
        self.assertEqual(stored[:2, :4].tolist(), [[2, 2, 2, 2]] * 2)
        self.assertEqual(stored[4, 4], 254)

    def test_a_colour_body_is_the_ndvi_tile_then_the_colour_and_gives_back_the_stored_ndvi(self):
        rng = np.random.default_rng(1)
        stack = np.zeros((4, tiles.TILE, tiles.TILE, 4), np.uint8)
        stack[..., :3] = (np.arange(tiles.TILE) // 2)[None, :, None, None]
        stack[..., 3] = rng.choice([0, 1, 2, 90, 255], (4, tiles.TILE, tiles.TILE))
        encoded = colour.encoder("webp-12")(stack)
        self.assertEqual(sorted(encoded), ["q1", "q2", "q3", "q4"])
        body = encoded["q3"][1]
        split = 8 + int.from_bytes(body[4:8], "little")
        ndvi = np.asarray(Image.open(io.BytesIO(body[:split])).convert("RGB"))
        rgb = Image.open(io.BytesIO(body[split:]))
        self.assertEqual((ndvi.shape, rgb.size, rgb.mode), ((tiles.TILE // 2, tiles.TILE // 2, 3), (tiles.TILE, tiles.TILE), "RGB"))
        shift = 2 * (2 * (np.arange(tiles.TILE)[:, None] % 2) + np.arange(tiles.TILE)[None, :] % 2)
        mark = ndvi[..., 1].repeat(2, axis=0).repeat(2, axis=1) >> shift & 3
        alpha = np.where(mark == colour.MEASURED, ndvi[..., 0].repeat(2, axis=0).repeat(2, axis=1), mark)
        self.assertTrue((alpha == colour.stored_ndvi(stack[2, ..., 3])).all())

    def test_a_block_file_holds_each_byte_of_each_quarter_and_the_bake_applies_its_rules(self):
        x, y = map(int, geo.mercator(8.40, 46.82, colour.ZOOM))
        west, south, east, north = geo.tile_bounds(colour.ZOOM, x, y)
        around, middle = [west - 0.01, south - 0.01, east + 0.01, north + 0.01], (south + north) / 2
        # Four zones from west to east, read at the columns 64, 192, 320 and 448: two looks; ten looks;
        # no near-infrared and no look in quarter 4; negative bands in the north, near 0 in the south.
        zone = lambda lon: np.clip(((lon - west) / (east - west) * 4).astype(int), 0, 3)
        dark = lambda lat, negative, tiny: np.where(lat > middle, negative, tiny)

        def band(name, q):
            def values(lat, lon):
                z = zone(lon)
                if name == "B04":
                    return np.where(z == 3, dark(lat, -300, 3), 600 + 100 * q)
                if name == "B08":
                    return np.select([z == 2, z == 3], [0, dark(lat, -500, 5)], 2500)
                if name == "observations":
                    return np.select([z == 0, (z == 2) & (q == 4)], [2.6, 0], 10.4)
                return np.full(np.broadcast(lat, lon).shape, {"B02": 400, "B03": 650}[name])
            return values

        with tempfile.TemporaryDirectory() as tmp:
            root, found = Path(tmp), {}
            for q in range(1, 5):
                for name in colour.BANDS:
                    path = f"Sentinel-2_mosaic_2025_Q{q}_TEST_0_0/{name}.tif"
                    found[path] = raster(root / path, around, band(name, q), "float32", -9999)
            block, empty = (x >> 2, y >> 2), ((x >> 2) + 1, y >> 2)
            files = {colour.block_path(2025, *at): root / colour.block_path(2025, *at) for at in (block, empty)}
            colour.write(colour.mosaics(found), block, files[colour.block_path(2025, *block)])
            colour.write({}, empty, files[colour.block_path(2025, *empty)])
            prepared = colour.Prepared(files, 2025)
            codes, looks = prepared.tile(x, y)
            gamma = lambda refl: round(255 * refl ** (1 / 2.2))
            self.assertEqual([codes[q - 1, 256, 192].tolist() for q in range(1, 5)],
                             [[gamma((600 + 100 * q) / 1e4), gamma(0.065), gamma(0.04), gamma(0.25)] for q in range(1, 5)])
            self.assertEqual(codes[0, 256, 320].tolist(), [gamma(0.07), gamma(0.065), gamma(0.04), 0], "the colour under alpha 0")
            self.assertEqual(looks[256, 320].tolist(), [10, 10, 10, 0], "the looks under alpha 0")
            self.assertEqual((looks[256, 64].tolist(), codes[0, 128, 448, 0], codes[0, 128, 448, 3]), ([2] * 4, 0, 0),
                             "the floor of the looks; a negative band is 0")
            clean = colour.quarters(prepared, colour.ZOOM, x, y)
            self.assertEqual(clean[2][256, 64, 3], 0, "fewer than 3 looks")
            self.assertAlmostEqual(colour.ndvi(clean[2][256, 192, 3]), 1700 / 3300, delta=0.01)
            self.assertEqual((clean[2][128, 448, 3], clean[2][384, 448, 3]), (2, 2), "a dark texel has NDVI −1")
            bounds = [west, south, (west + east) / 2, north]
            stack = colour.masked(prepared, bounds, colour.ZOOM, x, y)
            self.assertTrue(stack[:, 256, 192].any() and not stack[:, 256, 320].any(), "0 outside the bounds")
            self.assertFalse(prepared.tile(4 * empty[0], 4 * empty[1])[1].any(), "a block without data is an empty file")
            self.assertEqual(files[colour.block_path(2025, *empty)].stat().st_size, 0)

class FetchTest(unittest.TestCase):
    def test_a_subset_is_the_window_of_the_bounds_one_pixel_wider(self):
        import tempfile
        from pathlib import Path

        import rasterio
        from affine import Affine

        values = np.arange(100 * 100, dtype=np.uint16).reshape(100, 100)
        with tempfile.TemporaryDirectory() as directory:
            source, out = Path(directory) / "day.tif", Path(directory) / "out"
            out.mkdir()
            profile = {"driver": "GTiff", "width": 100, "height": 100, "count": 1, "dtype": "uint16",
                       "crs": "EPSG:4326", "transform": Affine(0.01, 0, 7, 0, -0.01, 48)}
            with rasterio.open(source, "w", **profile) as dst:
                dst.write(values, 1)
            colour.subset(str(source), [7.2, 47.2, 7.4, 47.4], out)
            colour.subset(str(source), [9.0, 47.2, 9.4, 47.4], out)
            self.assertEqual([path.name for path in out.iterdir()], ["day.tif"])
            with rasterio.open(out / "day.tif") as src:
                self.assertEqual(src.transform, Affine(0.01, 0, 7.19, 0, -0.01, 47.41))
                self.assertTrue((src.read(1) == values[59:81, 19:41]).all())


if __name__ == "__main__":
    unittest.main()
