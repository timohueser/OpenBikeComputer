"""Scalgo WCS windows keep their native grid and can resume after an invalid response."""

import tempfile
import unittest
from pathlib import Path
from unittest import mock

import numpy as np
import rasterio
from rasterio.io import MemoryFile
from rasterio.transform import from_origin

from tools.trailview import scalgo, sources


class ScalgoTest(unittest.TestCase):
    def test_interrupted_windows_resume_and_join_on_the_native_grid(self):
        # A six-by-four pixel capture, split into four requests including a one-row edge.
        box = (108138, 6685748, 108150, 6685756)
        requests = []
        interrupted = True

        def get(url, params, check):
            edges = [tuple(map(int, value[2:-1].split(","))) for key, value in params if key == "subset"]
            (w, e), (s, n) = edges
            requests.append((w, s, e, n))
            if interrupted and len(requests) == 2:
                check(b"<ExceptionReport/>")
            width, height = (e - w) // 2, (n - s) // 2
            with MemoryFile() as mem:
                with mem.open(driver="GTiff", crs="EPSG:3067", transform=from_origin(w, n, 2, 2),
                              width=width, height=height, count=1, dtype="int16", nodata=-9999) as dst:
                    values = np.full((height, width), 410, dtype=np.int16)
                    values[:, 0] = -9999 if w == box[0] else 310
                    dst.write(values, 1)
                body = mem.read()
            check(body)
            return body

        source = {"fetch": {"url": "wcs"}, "extent": [19, 59, 21, 61]}
        entry = {"layer": "Maanpeite2022Scalgo", "legend": {"classes": [["410", "bare-soil"]]}}
        self.assertIsNone(scalgo.grid([22, 60, 23, 61], source["extent"]))
        self.assertEqual(scalgo.grid([0, 0, 90, 85], source["extent"]), scalgo.grid(source["extent"], source["extent"]))
        with tempfile.TemporaryDirectory() as work, mock.patch.object(scalgo, "WINDOW_PIXELS", 3), \
                mock.patch.object(scalgo, "grid", return_value=box), mock.patch.object(sources, "get", get):
            out = Path(work)
            with self.assertRaises(rasterio.errors.RasterioIOError):
                scalgo.fetch_windows(source, entry, source["extent"], out)
            self.assertFalse((out / "landcover.tif").exists())
            interrupted = False
            scalgo.fetch_windows(source, entry, source["extent"], out)
            self.assertEqual(len(set(requests)), 4)
            self.assertEqual(requests[1], requests[2])
            self.assertEqual(len(requests), 5)
            with rasterio.open(out / "landcover.tif") as dst:
                self.assertEqual(tuple(dst.bounds), box)
                np.testing.assert_array_equal(dst.read(1), [[0, 410, 410, 0, 410, 410]] * 4)
