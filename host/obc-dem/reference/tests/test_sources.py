"""What each adapter asks a service for, and what it does with the answer.

No test here reaches the network. A request is held as the URL it would send, and the one
adapter that parses bytes itself — France, which is served raw float32 over WMS — is held
against a synthetic answer. The live check is a row's `summit`, where the row has one:
`check_summit` in `ingest/cli.py` holds the model to it once per prepare.
"""

import gzip
import http.client
import io
import json
import math
import os
import sys
import time
import unittest
import unittest.mock
import urllib.error
import urllib.parse
import zipfile
from functools import partial
from http.server import SimpleHTTPRequestHandler
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np
import rasterio
from pyproj import Transformer
from rasterio.crs import CRS
from rasterio.transform import Affine

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ingest  # noqa: E402
import ingest.sources.base  # noqa: E402
import ingest.sources.bulk  # noqa: E402
import ingest.sources.cog  # noqa: E402
import ingest.sources.si  # noqa: E402
import ingest.sources.stac  # noqa: E402
from ingest.sources import de as de_module  # noqa: E402
from ingest.sources import fr as fr_module  # noqa: E402
from ingest.sources import gb as gb_module  # noqa: E402
from ingest.sources import pt as pt_module  # noqa: E402
from ingest.sources import sk as sk_module  # noqa: E402
from ingest.sources.grid import grid_squares  # noqa: E402
from ingest.sources.nz import sheets as nz_sheets  # noqa: E402
from ingest.sources.protocols import MAX_PIXELS, request_boxes  # noqa: E402
from http_serving import serve  # noqa: E402

BOX = (6.8255, 45.9257, 6.8495, 45.9417)  # about 1.9 x 1.8 km over Chamonix

#: One small box per source with an adapter. A request is only ever built from a box the split
#: has already cut, so these tests go through `request_boxes` the way `TiledService.fetch` does.
BOXES = {
    "ch": (8.3800, 46.7800, 8.4200, 46.8200),
    "fr": (2.8019, 45.5204, 2.8259, 45.5364),
    "us": (-106.4583, 39.1091, -106.4323, 39.1265),
    "no": (8.2925, 61.6230, 8.3325, 61.6496),
    "es": (-4.8666, 43.1888, -4.8406, 43.2062),
    "nl": (6.0079, 50.7453, 6.0339, 50.7627),
    "gb-eng": (-3.2227, 54.4469, -3.2007, 54.4615),
    "at": (12.6829, 47.0671, 12.7049, 47.0817),
    "ca": (-73.5983, 45.4968, -73.5763, 45.5114),
    "it-bz": (10.5337, 46.5016, 10.5557, 46.5162),
    "de-nw": (8.5462, 51.2682, 8.5722, 51.2856),
    "de-he": (9.9287, 50.4908, 9.9507, 50.5054),
    "de-bw": (7.9934, 47.8666, 8.0154, 47.8812),
    "de-mv": (13.5984, 53.4794, 13.6204, 53.4941),
    "de-st": (10.6046, 51.7918, 10.6266, 51.8064),
    "de-by": (10.9743, 47.4138, 10.9963, 47.4284),
    "de-sn": (12.9432, 50.4213, 12.9652, 50.4359),
    "de-th": (10.7351, 50.6524, 10.7571, 50.6670),
    "de-ni": (10.6084, 51.7508, 10.6304, 51.7654),
    "dk": (9.8220, 56.2948, 9.8440, 56.3094),
    "se": (18.4830, 67.8955, 18.5050, 67.9101),
    "fi": (21.2576, 69.2995, 21.2796, 69.3141),
    "nz": (170.1310, -43.6020, 170.1530, -43.5880),
    "it-tn": (10.8620, 46.1510, 10.8840, 46.1656),
    "it": (7.2552, 45.5094, 7.2772, 45.5254),
    "pl": (15.7289, 50.7280, 15.7509, 50.7440),
    "sk": (20.1232, 49.1564, 20.1452, 49.1724),
    "cz": (15.7289, 50.7280, 15.7509, 50.7440),
}


def split(key):
    """The sub-boxes `fetch` would ask for, for one source's verification box."""

    source = ingest.SOURCES[key]
    return request_boxes(BOXES[key], source.resolution_m, getattr(source, "epsg", None),
                         getattr(source, "cap", MAX_PIXELS))


class TempCase(unittest.TestCase):
    """A test that needs somewhere to write rasters."""

    def setUp(self):
        self.work = TemporaryDirectory()
        self.root = Path(self.work.name)
        self.inputs = self.root / "input"
        self.inputs.mkdir()
        self.addCleanup(self.work.cleanup)


def query(url):
    """A service URL as its path and a case-folded dict of its query."""

    parts = urllib.parse.urlsplit(url)
    values = urllib.parse.parse_qs(parts.query, keep_blank_values=True)
    return (f"{parts.scheme}://{parts.netloc}{parts.path}",
            {key.lower(): value for key, value in values.items()})


class Requests(unittest.TestCase):
    """Every live adapter's request, held as the URL it would send.

    The box is the source's own verification box, cut by `request_boxes` first, because a
    request is never built from anything else and `output_size` refuses a box the split
    left too large.
    """

    def test_every_split_sub_box_stays_inside_the_pixel_cap(self):
        """The split is what keeps a request from coming back coarsened, so it is the
        first thing to hold: every adapter, every sub-box of its documented box."""

        for key in BOXES:
            source = ingest.SOURCES[key]
            if not isinstance(source, ingest.sources.protocols.TiledService):
                continue  # a tile grid and a STAC search are not sized in pixels
            with self.subTest(key):
                boxes = split(key)
                self.assertGreaterEqual(len(boxes), 1)
                for box in boxes:
                    span_x, span_y = ingest.sources.protocols.spans(box, source.epsg)
                    self.assertLessEqual(span_x / source.resolution_m, source.cap + 1)
                    self.assertLessEqual(span_y / source.resolution_m, source.cap + 1)
                # The sub-boxes tile the box exactly.
                self.assertAlmostEqual(min(b[0] for b in boxes), BOXES[key][0])
                self.assertAlmostEqual(min(b[1] for b in boxes), BOXES[key][1])
                self.assertAlmostEqual(max(b[2] for b in boxes), BOXES[key][2])
                self.assertAlmostEqual(max(b[3] for b in boxes), BOXES[key][3])

    def test_a_box_far_from_its_grids_central_meridian_is_cut_until_every_piece_fits(self):
        """Norway's west coast is 10° from the middle of UTM 33, where the grid is turned against
        the degrees, so an even cut by the box's span is not enough: every piece must fit."""

        source = ingest.SOURCES["no"]
        tile = (4.653056, 59.179008, 4.718592, 59.244544)  # the lattice tile 4999/4167
        boxes = request_boxes(tile, source.resolution_m, source.epsg)
        for box in boxes:
            ingest.sources.protocols.output_size(box, source.resolution_m, "no", source.epsg)
        self.assertAlmostEqual(min(b[0] for b in boxes), tile[0])
        self.assertAlmostEqual(max(b[3] for b in boxes), tile[3])

    def test_denmark_asks_for_boxes_its_gateway_answers_in_time(self):
        """Dataforsyningen's gateway times out a 2000-pixel request while it is busy."""

        source = ingest.SOURCES["dk"]
        self.assertEqual(source.cap, 1000)
        for box in split("dk"):
            px, py = ingest.sources.protocols.output_size(box, source.resolution_m, "dk", source.epsg)
            self.assertLessEqual(max(px, py), 1000)

    def test_a_request_over_the_cap_is_refused_and_not_coarsened(self):
        """Asking a service for fewer pixels than the box holds gets a coarser raster
        back, and a quietly coarser reference is the failure this archive must not have."""

        with self.assertRaises(ingest.Refuse) as refusal:
            ingest.sources.protocols.pixels(MAX_PIXELS + 1, "a box nobody split")
        self.assertIn("was not split small enough", str(refusal.exception))

    def test_the_arcgis_request_asks_for_float32_metres_in_wgs84(self):
        """3DEP resamples to the size it is asked for, so the size and the type are stated."""

        box = split("us")[0]
        path, values = query(ingest.SOURCES["us"].url(box))
        self.assertTrue(path.endswith("/3DEPElevation/ImageServer/exportImage"))
        self.assertEqual(values["bbox"], [",".join(str(value) for value in box)])
        self.assertEqual((values["bboxsr"], values["imagesr"]), (["4326"], ["4326"]))
        self.assertEqual((values["format"], values["pixeltype"], values["f"]),
                         (["tiff"], ["F32"], ["image"]))
        px, py = (int(value) for value in values["size"][0].split(","))
        self.assertLessEqual(max(px, py), MAX_PIXELS)
        self.assertGreater(min(px, py), 1000)

    def test_a_wcs_20_request_names_the_coverage_its_axes_and_the_output_size(self):
        """WCS 2.0 answers at the coverage's native step unless it is asked otherwise, and
        a label the server does not know is a refusal, so both are in every request."""

        for key, coverage, epsg, axes in (("es", "Elevacion4258_5", 4326, ("long", "lat")),
                                          ("nl", "dtm_05m", 28992, ("x", "y")),
                                          ("de-nw", "nw_dgm", 25832, ("x", "y")),
                                          ("de-he", "he_dgm1", 25832, ("E", "N"))):
            with self.subTest(key):
                source = ingest.SOURCES[key]
                _, values = query(source.url(split(key)[0]))
                self.assertEqual(values["version"], ["2.0.1"])
                self.assertEqual(values["request"], ["GetCoverage"])
                self.assertEqual(values["coverageid"], [coverage])
                self.assertEqual(values["format"], ["image/tiff"])
                self.assertEqual(source.epsg, epsg)

                subsets = sorted(values["subset"])
                self.assertEqual([value.split("(")[0] for value in subsets], sorted(axes))
                scale = dict(part.split("(") for part in values["scalesize"][0].split(","))
                self.assertEqual(sorted(scale), sorted(axes))
                for size in scale.values():
                    self.assertLessEqual(int(size.rstrip(")")), MAX_PIXELS)

    def test_a_projected_wcs_request_encloses_the_box_in_the_services_own_grid(self):
        """The subsets are metres on the national grid, and they enclose the box.

        A projected grid's axes are not the box's and its edges are curves, so the request
        is the rectangle that contains the densified edges. It reaches a little past the
        box, which is what keeps a curved edge from cutting a corner off.
        """

        source = ingest.SOURCES["de-nw"]
        box = split("de-nw")[0]
        _, values = query(source.url(box))
        subsets = {part.split("(")[0]: part.split("(")[1].rstrip(")").split(",")
                   for part in values["subset"]}
        to_grid = Transformer.from_crs("EPSG:4326", f"EPSG:{source.epsg}", always_xy=True)
        for lon, lat in ((box[0], box[1]), (box[2], box[1]), (box[0], box[3]), (box[2], box[3])):
            x, y = to_grid.transform(lon, lat)
            self.assertLessEqual(float(subsets["x"][0]), x)
            self.assertGreaterEqual(float(subsets["x"][1]), x)
            self.assertLessEqual(float(subsets["y"][0]), y)
            self.assertGreaterEqual(float(subsets["y"][1]), y)

    def test_a_wcs_20_request_is_clipped_to_the_coverage_envelope(self):
        """A subset outside the envelope is an `InvalidSubsetting` refusal, so a box that
        runs past the state's edge is clipped, and one wholly outside is not asked for."""

        source = ingest.SOURCES["de-he"]
        box = split("de-he")[0]
        (lo_x, lo_y, hi_x, hi_y), _ = ingest.sources.protocols.projected_box(box, source.epsg)
        self.addCleanup(setattr, source, "envelope", None)

        source.envelope = (hi_x + 1000, lo_y, hi_x + 2000, hi_y)
        self.assertIsNone(source.url(box))

        mid_x = (lo_x + hi_x) / 2
        source.envelope = (mid_x, lo_y - 1000, hi_x + 1000, hi_y + 1000)
        _, values = query(source.url(box))
        subsets = {part.split("(")[0]: [float(v) for v in part.split("(")[1].rstrip(")").split(",")]
                   for part in values["subset"]}
        self.assertEqual(subsets["E"], [mid_x, hi_x])
        self.assertEqual(subsets["N"], [lo_y, hi_y])

    def test_a_wcs_10_request_is_clipped_to_the_coverage_envelope(self):
        """Denmark and Saxony-Anhalt refuse a bbox past the envelope, so it is clipped the same way,
        and Denmark refuses a clip under two pixels wide."""

        source = ingest.SOURCES["de-st"]
        box = split("de-st")[0]
        (lo_x, lo_y, hi_x, hi_y), _ = ingest.sources.protocols.projected_box(box, source.epsg)
        whole = int(query(source.url(box))[1]["width"][0])
        self.addCleanup(setattr, source, "envelope", None)

        source.envelope = (hi_x + 1000, lo_y, hi_x + 2000, hi_y)
        self.assertIsNone(source.url(box))

        mid_x = (lo_x + hi_x) / 2
        source.envelope = (mid_x, lo_y - 1000, hi_x + 1000, hi_y + 1000)
        _, values = query(source.url(box))
        self.assertEqual([float(v) for v in values["bbox"][0].split(",")], [mid_x, lo_y, hi_x, hi_y])
        self.assertEqual(int(values["width"][0]), round(whole / 2))

        step = source.resolution_m
        source.envelope = (lo_x - 1000, lo_y - 1000, lo_x + 1.3 * step, hi_y + 1000)
        self.assertIsNone(source.url(box))
        source.envelope = (lo_x - 1000, lo_y - 1000, lo_x + 2 * step, hi_y + 1000)
        self.assertEqual(int(query(source.url(box))[1]["width"][0]), 2)
        source.envelope = (lo_x - 1000, lo_y - 1000, hi_x + 1000, lo_y + 1.3 * step)
        self.assertIsNone(source.url(box))

    def test_the_wcs_10_envelope_is_the_one_on_the_rows_grid(self):
        """Piedmont states its envelope in EPSG:4326 first, and Denmark writes the code in lower case."""

        describe = ('<gml:Envelope srsName="EPSG:4326"><gml:pos>6.27 43.88</gml:pos><gml:pos>9.48 46.64'
                    '</gml:pos></gml:Envelope><gml:Envelope srsName="epsg:32632"><gml:pos dimension="2">'
                    '290748 4861375</gml:pos><gml:pos dimension="2">536649 5165171</gml:pos></gml:Envelope>')
        native_envelope = ingest.sources.protocols.native_envelope
        self.assertEqual(native_envelope(describe, 32632, "it-21"), (290748.0, 4861375.0, 536649.0, 5165171.0))
        with self.assertRaises(ingest.Refuse):
            native_envelope(describe, 25832, "it-21")

    def test_a_wcs_10_describe_names_the_coverage_and_carries_the_rows_credential(self):
        protocols = ingest.sources.protocols
        asked = []
        self.addCleanup(setattr, protocols, "http_get", protocols.http_get)
        protocols.http_get = lambda url, **kw: asked.append(url) or b"<ExceptionReport/>"
        with unittest.mock.patch.dict(os.environ, {"OBC_REFERENCE_DK_TOKEN": "a-key"}):
            with self.assertRaises(ingest.Refuse):
                ingest.SOURCES["dk"].describe()
        _, values = query(asked[0])
        self.assertEqual((values["version"], values["request"], values["coverage"], values["token"]),
                         (["1.0.0"], ["DescribeCoverage"], ["dhm_terraen"], ["a-key"]))

    def test_an_envelope_that_misses_the_rows_extent_is_refused(self):
        """An envelope read wrong would clip every box to nothing and keep the blocks as empty."""

        protocols = ingest.sources.protocols
        self.addCleanup(setattr, protocols, "http_get", protocols.http_get)
        protocols.http_get = lambda url, **kw: (
            b'<gml:Envelope srsName="EPSG:25832"><gml:pos>-900000 100</gml:pos>'
            b'<gml:pos>-800000 200</gml:pos></gml:Envelope>')
        with self.assertRaises(ingest.Refuse) as refusal:
            ingest.SOURCES["de-st"].describe()
        self.assertIn("does not meet the row's extent", str(refusal.exception))

    def test_fetch_keeps_the_boxes_in_order_and_skips_the_ones_outside(self):
        """The requests of one box run in a pool; what comes back is still one file per
        sub-box in the split's order, with nothing for a box the service holds nothing of."""

        class Fake(ingest.sources.protocols.TiledService):
            def request(self, box):
                return None if box[0] < BOX[0] + 0.012 else b"II*\x00" + repr(box).encode()

        fake = Fake("fk", "Testland", "fake", 0.5, "CC0", "EGM2008")
        boxes = list(request_boxes(BOX, 0.5))
        self.assertGreater(len(boxes), 2)
        with TemporaryDirectory() as directory:
            paths = fake.fetch(BOX, Path(directory))
            kept = [box for box in boxes if box[0] >= BOX[0] + 0.012]
            self.assertEqual(len(paths), len(kept))
            for path, box in zip(paths, kept):
                self.assertEqual(path.read_bytes(), b"II*\x00" + repr(box).encode())
            self.assertEqual(fake.fetch(BOX, Path(directory)), paths)  # cached, in the same order

    def test_a_box_that_a_server_cannot_read_while_it_reads_others_is_recorded(self):
        """A mosaic can hold a file that its server cannot read: that box answers 500 after every
        retry while a box the prepare read before still has heights. Anything else stops the run:
        no box read yet, a server whose storage has gone, a 503, a 4xx, or two such boxes."""

        def tiff(value, nodata=-1):
            with rasterio.MemoryFile() as memory:
                with memory.open(driver="GTiff", width=2, height=2, count=1, dtype="int16", nodata=nodata,
                                 crs="EPSG:4326", transform=Affine(0.1, 0, 0, 0, -0.1, 1)) as dst:
                    dst.write(np.full((1, 2, 2), value, "int16"))
                return memory.read()

        heights = tiff(7)

        class Fake(ingest.sources.protocols.TiledService):
            def request(self, box):
                self.asked.append(box)
                code = self.answer(box, self.asked.count(box))
                if code is None:
                    return heights
                try:
                    raise urllib.error.HTTPError("https://wcs", code, "no", {}, None)
                except urllib.error.HTTPError as error:
                    raise ingest.Refuse(f"fk: HTTP {code} after 4 retries") from error

        boxes = list(request_boxes(BOX, 0.5))
        label = ingest.sources.protocols.label
        with TemporaryDirectory() as directory:
            fake = Fake("fk", "Testland", "fake", 0.5, "CC0", "EGM2008")
            fake.shared, fake.asked = Path(directory) / "shared", []
            # A sea of undeclared void is no proof that the server reads files.
            with unittest.mock.patch.object(Fake, "request", lambda self, box: tiff(-9999, nodata=None)):
                fake.fetch(BOX, Path(directory) / "sea")
            self.assertFalse(fake.known().exists())
            fake.answer = lambda box, n: 500
            with self.assertRaises(ingest.Refuse):
                fake.fetch(BOX, Path(directory) / "first")  # no box read yet

            fake.answer = lambda box, n: None
            fake.fetch(BOX, Path(directory) / "read")
            # The pool keeps whichever box came back first; the broken boxes are the others.
            known = tuple(float(value) for value in fake.known().read_text().split(","))
            broken = [box for box in boxes if tuple(box) != known]
            self.assertEqual(len(broken), len(boxes) - 1)

            fake.missing, fake.asked = [], []
            fake.answer = lambda box, n: 500 if box == broken[0] else None
            self.assertEqual(len(fake.fetch(BOX, Path(directory) / "hole")), len(boxes) - 1)
            self.assertEqual((fake.missing, fake.asked.count(broken[0])), ([label(broken[0])], 2))

            fake.missing, fake.asked = [], []
            fake.answer = lambda box, n: 500 if box == broken[0] and n == 1 else None
            self.assertEqual(len(fake.fetch(BOX, Path(directory) / "restart")), len(boxes))
            self.assertEqual((fake.missing, fake.asked.count(broken[0])), ([], 2),
                             "an outage that ended during the check")

            for answer, refusal in (
                    (lambda box, n: 500, "HTTP 500"),  # storage gone: the known box fails too
                    (lambda box, n: 503 if box == broken[0] else None, "HTTP 503"),
                    (lambda box, n: 400 if box == broken[0] else None, "HTTP 400"),
                    (lambda box, n: 500 if box in broken[:2] else None, "cannot read 2 boxes")):
                fake.missing, fake.asked, fake.answer = [], [], answer
                # The fetch has fewer boxes than the cap, so the cap is one here.
                with self.subTest(refusal), self.assertRaises(ingest.Refuse) as stop, \
                        unittest.mock.patch.object(ingest.sources.protocols, "MOST_MISSING", 1):
                    fake.fetch(BOX, Path(directory) / refusal)
                self.assertIn(refusal, str(stop.exception))

    def test_the_envelope_is_read_on_the_rows_axes_whatever_order_the_server_states(self):
        describe = ('<gml:Envelope srsName="…" axisLabels="N E"><gml:lowerCorner>5263999.5 387999.5'
                    '</gml:lowerCorner><gml:upperCorner>5520000.5 611000.5</gml:upperCorner>')
        envelope_of = ingest.sources.protocols.envelope_of
        self.assertEqual(envelope_of(describe, ("E", "N"), "de-bw"),
                         (387999.5, 5263999.5, 611000.5, 5520000.5))
        with self.assertRaises(ingest.Refuse):
            envelope_of(describe, ("x", "y"), "de-bw")
        with self.assertRaises(ingest.Refuse):
            envelope_of("<ExceptionReport/>", ("E", "N"), "de-bw")

    def test_describe_coverage_carries_the_rows_credential(self):
        """A keyed WCS answers `DescribeCoverage` only to the key, and `fetch` describes
        before it asks for a raster, so a keyless describe blocks the whole run."""

        source = ingest.SOURCES["fi"]
        asked = []
        protocols = ingest.sources.protocols
        self.addCleanup(setattr, protocols, "http_get", protocols.http_get)
        protocols.http_get = lambda url, **kw: asked.append(url) or b"<ExceptionReport/>"
        with unittest.mock.patch.dict(os.environ, {"OBC_REFERENCE_FI_TOKEN": "a-key"}):
            with self.assertRaises(ingest.Refuse):
                source.describe()
        self.assertIn("api-key=a-key", asked[0])

    def test_the_wcs_10_request_states_a_bbox_with_a_width_and_a_height(self):
        """Norway and Denmark answer WCS 1.0.0, which sizes its grid differently from
        2.0.1 and names a format with the server's own word rather than a media type."""

        for key, coverage, epsg, image in (("no", "nhm_dtm_topo_25833", 25833, "GeoTIFF"),
                                           ("dk", "dhm_terraen", 25832, "GTiff")):
            with self.subTest(key):
                source = ingest.SOURCES[key]
                _, values = query(source.url(split(key)[0]))
                self.assertEqual(values["version"], ["1.0.0"])
                self.assertEqual(values["coverage"], [coverage])
                self.assertEqual(values["crs"], [f"EPSG:{epsg}"])
                self.assertEqual(values["format"], [image])
                self.assertNotIn("subset", values)
                self.assertEqual(len(values["bbox"][0].split(",")), 4)
                self.assertLessEqual(max(int(values["width"][0]), int(values["height"][0])),
                                     MAX_PIXELS)

    def test_a_coverage_that_refuses_scalesize_is_asked_without_it(self):
        """Several servers answer `ScaleAxisUndefined` however the axes are named, so those
        rows take the coverage's native step instead."""

        for key in ("it-bz", "it", "pl", "sk"):
            with self.subTest(key):
                _, values = query(ingest.SOURCES[key].url(split(key)[0]))
                self.assertNotIn("scalesize", values)
                self.assertEqual(len(values["subset"]), 2)
        self.assertIn("scalesize", query(ingest.SOURCES["de-he"].url(split("de-he")[0]))[1])

    def test_only_a_row_that_opts_in_asks_for_a_compressed_tiff(self):
        """Some servers refuse the parameter, so it is never the default."""

        self.assertIn("geotiff:compression", query(ingest.SOURCES["pl"].url(split("pl")[0]))[1])
        self.assertNotIn("geotiff:compression", query(ingest.SOURCES["de-he"].url(split("de-he")[0]))[1])
        self.assertEqual(query(ingest.SOURCES["cz"].url(split("cz")[0]))[1]["compression"], ["LZ77"])
        self.assertNotIn("compression", query(ingest.SOURCES["us"].url(split("us")[0]))[1])

    def test_the_czech_request_names_a_nodata_and_3dep_does_not(self):
        """Without one, ČÚZK answers 0 for the land abroad, which is a height."""

        self.assertEqual(query(ingest.SOURCES["cz"].url(split("cz")[0]))[1]["nodata"], ["-32768"])
        self.assertNotIn("nodata", query(ingest.SOURCES["us"].url(split("us")[0]))[1])

    def test_the_wcs_11_request_states_the_grid_at_the_products_own_step(self):
        """A 1.1.1 server answers a single pixel when the grid is left out of the request,
        and a coarser step if it is asked for one, so the step is always the product's."""

        source = ingest.SOURCES["ca"]
        _, values = query(source.url(split("ca")[0]))
        self.assertEqual(values["version"], ["1.1.1"])
        self.assertEqual(values["identifier"], ["dtm"])
        self.assertEqual(values["format"], ["image/geotiff"])
        low_x, low_y, high_x, high_y, crs = values["boundingbox"][0].split(",")
        self.assertEqual(crs, f"urn:ogc:def:crs:EPSG::{source.epsg}")
        # The grid starts at the north-west corner and steps east and south from it.
        self.assertEqual(values["gridorigin"], [f"{low_x},{high_y}"])
        self.assertEqual(values["gridoffsets"], ["1.0,-1.0"])
        self.assertGreater(float(high_x), float(low_x))
        self.assertGreater(float(high_y), float(low_y))

    def test_a_box_larger_than_the_cap_becomes_several_requests(self):
        """Half-metre LiDAR overruns every server's size cap, so the box is cut up."""

        wide = (6.0, 46.0, 6.03, 46.03)  # about 2.3 km by 3.3 km: over the cap on both axes
        for key in ("us", "nl"):
            with self.subTest(key):
                source = ingest.SOURCES[key]
                boxes = list(request_boxes(wide, source.resolution_m, source.epsg))
                self.assertGreater(len(boxes), 1)
                self.assertAlmostEqual(min(box[0] for box in boxes), wide[0])
                self.assertAlmostEqual(max(box[3] for box in boxes), wide[3])
                for box in boxes:
                    _, values = query(source.url(box))
                    sizes = (values["size"][0].split(",") if key == "us"
                             else [part.split("(")[1].rstrip(")")
                                   for part in values["scalesize"][0].split(",")])
                    self.assertLessEqual(max(int(size) for size in sizes), MAX_PIXELS)


class NamedGrids(unittest.TestCase):
    """The states that publish one file per grid square: the name is arithmetic."""

    def test_a_box_becomes_the_squares_it_touches(self):
        for key, tile_km, expect in (("de-by", 1, "650_5253.tif"),
                                     ("de-sn", 2, "dgm1_33354_5586_2_sn_tiff.zip"),
                                     ("de-th", 1, "dgm1_32_623_5613_1_th_2020-2025.zip")):
            with self.subTest(key):
                source = ingest.SOURCES[key]
                self.assertEqual(source.tile_km, tile_km)
                names = [name for name, _ in source.files(BOXES[key])]
                self.assertIn(expect, names)
                for name, url in source.files(BOXES[key]):
                    self.assertTrue(url.startswith(source.base))
                    self.assertTrue(url.endswith(name))

    def test_a_slovenian_square_is_named_in_the_folder_of_its_flight_block(self):
        """The block is not arithmetic: Triglav's square is in `b_37`, a square 16 km east of
        it in `b_36`, and a square at sea is not published at all."""

        source = ingest.SOURCES["si"]
        self.assertEqual(source.files((13.8360, 46.3780, 13.8370, 46.3790)),
                         [("TM1_410_138.xyz", "https://gis.arso.gov.si/lidar/dmr1/b_37/D96TM/TM1_410_138.txt")])
        self.assertEqual((ingest.sources.si.blocks()[425, 138], ingest.sources.si.blocks()[426, 138]), (37, 36))
        self.assertEqual(source.files((13.30, 45.40, 13.31, 45.41)), [])

    def test_a_friulian_box_names_the_zip_of_each_map_element_it_meets(self):
        """Monte Canin is in element 050023; a box on the corner of four elements needs four."""

        source = ingest.SOURCES["it-36"]
        self.assertEqual(source.files((13.4400, 46.3590, 13.4410, 46.3600)),
                         [("DTM01_PCR_050023_RDN2008_TM33.zip",
                           "https://irdat.regione.fvg.it/cartogdownload/DTM_PCR/1M/6708/DTM01_PCR_050023_RDN2008_TM33.zip")])
        self.assertEqual(len(source.files((13.4570, 46.3740, 13.4580, 46.3750))), 4)
        self.assertEqual(source.files((12.0, 45.0, 12.1, 45.1)), [])

    def test_a_two_kilometre_grid_only_names_even_squares(self):
        """Saxony publishes 2 km squares, so an odd kilometre is not a file."""

        for name, _ in ingest.SOURCES["de-sn"].files(BOXES["de-sn"]):
            parts = name.split("_")
            east, north = int(parts[1][2:]), int(parts[2])
            self.assertEqual((east % 2, north % 2), (0, 0), name)

    def test_baden_wuerttembergs_squares_start_on_an_odd_kilometre_of_easting(self):
        """The published names run 457, 459, … east and 5268, 5270, … north, and the
        Feldberg box is inside `dgm1_32_425_5302_2_bw.zip`."""

        names = [name for name, _ in ingest.SOURCES["de-bw"].files(BOXES["de-bw"])]
        for name in names:
            parts = name.split("_")
            east, north = int(parts[2]), int(parts[3])
            self.assertEqual((east % 2, north % 2), (1, 0), name)
        self.assertIn("dgm1_32_425_5302_2_bw.zip", names)

    def test_the_nztopo50_sheet_of_a_box_is_the_one_linz_publishes(self):
        """New Zealand's index is arithmetic, so these constants are the whole adapter.

        The corners are read off the published tiles: sheet `AS21` runs from NZTM2000
        (1 492 000, 6 198 000), and `BX15`, the sheet Aoraki stands on, from
        (1 348 000, 5 154 000). A wrong constant names a sheet whose window misses the
        box, which refuses rather than writing the wrong heights, and this holds it
        before that.
        """

        to_wgs84 = Transformer.from_crs(2193, 4326, always_xy=True)
        for sheet, (east, north) in (("AS21", (1_492_000, 6_198_000)),
                                     ("AS22", (1_516_000, 6_198_000)),
                                     ("AT21", (1_492_000, 6_162_000)),
                                     ("BX15", (1_348_000, 5_154_000)),
                                     ("CJ21", (1_492_000, 4_758_000))):
            with self.subTest(sheet):
                # A small box well inside the sheet, so only that one sheet is named.
                lon, lat = to_wgs84.transform(east + 12_000, north + 18_000)
                self.assertEqual(nz_sheets((lon - 0.002, lat - 0.002, lon + 0.002, lat + 0.002)),
                                 [sheet])

        # Aoraki's own box, which the live probe was measured over.
        source = ingest.SOURCES["nz"]
        self.assertEqual([name for name, _ in source.urls(BOXES["nz"])], ["BX15.tiff"])
        self.assertTrue(source.urls(BOXES["nz"])[0][1].endswith(
            "/new-zealand/new-zealand/dem_1m/2193/BX15.tiff"))

    def test_the_trentino_grid_square_is_named_after_its_corner(self):
        """Trentino's file name is the square's corner in hundreds of metres.

        That is what the province's own WFS index says: the square at EPSG:25832
        (643 500, 5 112 000) is `5h643551120_DTM.asc`. So no index has to be read.
        """

        source = ingest.SOURCES["it-tn"]
        to_wgs84 = Transformer.from_crs(25832, 4326, always_xy=True)
        lon, lat = to_wgs84.transform(643_500 + 250, 5_112_000 + 250)
        inside = (lon - 0.0005, lat - 0.0005, lon + 0.0005, lat + 0.0005)
        self.assertEqual([name for name, _ in source.files(inside)],
                         ["5h643551120_DTM.asc"])

        names = [name for name, _ in source.files(BOXES["it-tn"])]
        self.assertEqual(sorted(names), names)
        self.assertEqual(len(names), len(set(names)))
        for name, url in source.files(BOXES["it-tn"]):
            self.assertRegex(name, r"^5h\d{4}\d{5}_DTM\.asc$")
            self.assertEqual(url,
                             "https://siatservices.provincia.tn.it/stemdata/"
                             f"2014_lidar_dtm_asc/{name}")
        # A square the survey did not reach answers 404, which is a coverage edge.
        self.assertTrue(source.skip_missing)

    def test_an_os_grid_reference_is_the_square_it_names(self):
        """Scotland's file names are OS grid references at three sizes; the corners are
        those of the published files."""

        for reference, square in (("NN16", (210_000, 760_000, 10_000)),
                                  ("NO10NE", (315_000, 705_000, 5_000)),
                                  ("NG2004", (120_000, 804_000, 1_000)),
                                  ("HU31", (430_000, 1_110_000, 10_000)),
                                  ("HY1700", (317_000, 1_000_000, 1_000))):
            with self.subTest(reference):
                self.assertEqual(gb_module.square_of(reference), square)
                self.assertEqual(gb_module.letters_at(square[0] + 1, square[1] + 1), reference[:2])
        for wrong in ("NI16", "NN123", "NN16XX"):
            with self.subTest(wrong):
                with self.assertRaises(ingest.Refuse):
                    gb_module.square_of(wrong)

    def test_scotland_takes_the_square_of_every_survey_that_meets_the_box(self):
        """The bucket listing is the index, page after page; a square beside the box is not
        read."""

        listings = {
            "lidar/phase-1/dtm/27700/gridded/NN": [
                ("lidar/phase-1/dtm/27700/gridded/NN15_1M_DTM_PHASE1.tif", "token"),
                ("lidar/phase-1/dtm/27700/gridded/NN15NW_50CM_DTM_PHASE1.tif", None)],
            "lidar/phase-3/dtm/27700/gridded/NN": [
                ("lidar/phase-3/dtm/27700/gridded/NN16_1M_DTM_PHASE3.tif", None)],
            "lidar/phase-4/dtm/27700/gridded/NN": [
                ("lidar/phase-4/dtm/27700/gridded/NN15NE_50CM_DTM_PHASE4.tif", None)],
            "lidar/national-lidar-programme/dtm/27700/gridded/NN": [
                ("lidar/national-lidar-programme/dtm/27700/gridded/"
                 "NN1458_50cm_DTM_ScotlandNationalLiDAR.tif", None)],
        }
        asked = []

        def get(url):
            asked.append(url)
            query_ = urllib.parse.parse_qs(urllib.parse.urlsplit(url).query)
            page = listings.get(query_["prefix"][0], [(None, None)])
            key, token = page[1 if "continuation-token" in query_ else 0]
            return ((f"<Key>{key}</Key>" if key else "")
                    + (f"<NextContinuationToken>{token}</NextContinuationToken>" if token else "")).encode()

        self.addCleanup(setattr, gb_module, "http_get", gb_module.http_get)
        gb_module.http_get = get
        source = gb_module.SurveyListing("x", "Scotland", "p", 0.5, "l", "Ordnance Datum Newlyn",
                                         base="https://bucket/", surveys=tuple(
                                             prefix[:-2] for prefix in listings))
        # A box round (214 000, 758 300), in NN15, NN15NW and NN1458 but not in NN15NE or NN16.
        box = (-5.0419, 56.6763, -5.0339, 56.6823)
        self.assertEqual([name for name, _ in source.urls(box)],
                         ["NN15_1M_DTM_PHASE1.tif", "NN15NW_50CM_DTM_PHASE1.tif",
                          "NN1458_50cm_DTM_ScotlandNationalLiDAR.tif"])
        self.assertEqual(source.urls(box)[0][1],
                         "https://bucket/lidar/phase-1/dtm/27700/gridded/NN15_1M_DTM_PHASE1.tif")
        self.assertEqual(len(asked), 5)  # two pages, three surveys, and nothing again

    def test_rhineland_palatinates_names_come_from_its_index(self):
        """The year in a name is only in the folder's index, and a square it does not name
        is outside the state."""

        index = b'<a href="dgm1_32_362_5510_1_rp_2023.tif">x</a> "dgm1_32_362_5510_1_rp_2023.tif"' \
                b' "dgm1_32_363_5510_1_rp_2019.tif"'
        self.addCleanup(setattr, de_module, "http_get", de_module.http_get)
        de_module.http_get = lambda url: index
        source = ingest.SOURCES["de-rp"]
        files = source.files((7.0880, 49.7290, 7.1050, 49.7320))  # squares 362 to 363, 5510
        self.assertEqual(files, [
            ("dgm1_32_362_5510_1_rp_2023.tif", source.base + "dgm1_32_362_5510_1_rp_2023.tif"),
            ("dgm1_32_363_5510_1_rp_2019.tif", source.base + "dgm1_32_363_5510_1_rp_2019.tif")])
        self.assertEqual(source.files((6.0, 47.0, 6.01, 47.01)), [])

    def test_the_squares_of_a_box_are_on_the_grid_and_distinct(self):
        squares = list(grid_squares((10.97, 47.41, 11.00, 47.43), 25832, 1000))
        self.assertTrue(all(x % 1000 == 0 and y % 1000 == 0 for x, y in squares))
        self.assertEqual(len(squares), len(set(squares)))


class StacSearch(unittest.TestCase):
    """Lower Saxony's tiles are indexed only by a search, so the search is the adapter."""

    def setUp(self):
        self.source = ingest.SOURCES["de-ni"]
        real = ingest.sources.stac.http_get
        self.addCleanup(lambda: setattr(ingest.sources.stac, "http_get", real))
        self.seen = []

    def answer(self, body):
        def get(url):
            self.seen.append(url)
            return body
        ingest.sources.stac.http_get = get

    def test_the_named_asset_of_every_item_becomes_a_file(self):
        self.answer(b'{"features": ['
                    b'{"id": "a", "assets": {"dgm1-tif": {"href": "https://x/L25/a.tif"}}},'
                    b'{"id": "b", "assets": {"dgm1-tif": {"href": "https://x/L16/b.tif"}}}]}')
        self.assertEqual(self.source.files((10.6, 51.75, 10.63, 51.77)),
                         [("a.tif", "https://x/L25/a.tif"), ("b.tif", "https://x/L16/b.tif")])
        self.assertIn("bbox=10.6,51.75,10.63,51.77", self.seen[0])

    def test_an_item_without_the_asset_is_refused_by_name(self):
        self.answer(b'{"features": [{"id": "a", "assets": {"thumbnail": {"href": "x"}}}]}')
        with self.assertRaises(ingest.Refuse) as refusal:
            self.source.files((10.6, 51.75, 10.63, 51.77))
        self.assertIn("dgm1-tif", str(refusal.exception))

    def test_an_answer_that_is_not_a_stac_search_is_refused(self):
        self.answer(b'{"message": "gateway timeout"}')
        with self.assertRaises(ingest.Refuse) as refusal:
            self.source.files((10.6, 51.75, 10.63, 51.77))
        self.assertIn("gateway timeout", str(refusal.exception))


class PortugalDataCentre(unittest.TestCase):
    """The DGT data centre: a search sent as a POST, and downloads behind a login session."""

    #: One item of the CDD's answer, as recorded: the `bbox` is on the national grid.
    ITEM = {"id": "MDT-2m-244374-05-2024", "bbox": [44000, 2, 0, 74000, 0, -2],
            "assets": {"data": {"href": "https://cdd.dgterritorio.gov.pt/dgt-be/v1/download/05810f70"}},
            "geometry": {"type": "Polygon", "coordinates": [[[-7.6153, 40.3336], [-7.6154, 40.3246],
                                                             [-7.6036, 40.3245], [-7.6036, 40.3335]]]}}
    #: The login form as Keycloak renders it, with its `&amp;`.
    FORM = ('<form id="kc-form-login" onsubmit="login.disabled = true; return true;" action="https://'
            'auth.cdd.dgterritorio.gov.pt/realms/dgterritorio/login-actions/authenticate?session_code=a'
            '&amp;execution=b&amp;client_id=aai-oidc-dgt" method="post">')

    def setUp(self):
        self.source = ingest.SOURCES["pt"]
        self.sent = []
        for module, name in ((ingest.sources.stac, "http_get"), (ingest.sources.bulk, "http_download")):
            self.addCleanup(setattr, module, name, getattr(module, name))

    def test_the_search_is_a_post_that_follows_the_token_of_the_next_page(self):
        second = dict(self.ITEM, id="MDT-2m-243374-05-2024")
        pages = [{"features": [self.ITEM], "links": [
                     {"rel": "next", "method": "POST", "href": "https://cdd.dgterritorio.gov.pt/dgt-be/v1/search?undefined",
                      "body": {"bbox": [-7.62, 40.315, -7.605, 40.33], "token": "next:MDT-2m:1"}}]},
                 {"features": [second], "links": []}]

        def get(url, data=None, headers=None):
            self.sent.append((url, json.loads(data), headers))
            return json.dumps(pages[len(self.sent) - 1]).encode()

        ingest.sources.stac.http_get = get
        names = [name for name, _ in self.source.files((-7.62, 40.315, -7.605, 40.33))]
        self.assertEqual(names, ["MDT-2m-243374-05-2024.tif", "MDT-2m-244374-05-2024.tif"])
        self.assertEqual(self.sent[0][1], {"bbox": [-7.62, 40.315, -7.605, 40.33],
                                           "collections": ["MDT-2m"], "limit": 500})
        self.assertEqual(self.sent[0][2], {"Content-Type": "application/json"})
        self.assertEqual(self.sent[1][1]["token"], "next:MDT-2m:1")

    def test_the_password_goes_only_to_the_dgt_login_form(self):
        self.assertEqual(pt_module.login_action(self.FORM, "pt login"),
                         "https://auth.cdd.dgterritorio.gov.pt/realms/dgterritorio/login-actions/"
                         "authenticate?session_code=a&execution=b&client_id=aai-oidc-dgt")
        for page in (self.FORM.replace("auth.cdd.dgterritorio.gov.pt", "dgterritorio.gov.pt.example.com"),
                     self.FORM.replace("https://", "http://"), "<html>maintenance</html>"):
            with self.subTest(page[-40:]), self.assertRaises(ingest.Refuse):
                pt_module.login_action(page, "pt login")

    def sign_in(self, *answers):
        """`sign_in` against a recorded login page, which answers each post with the next
        `(landed, cookies)`: the form it posted, or its refusal."""

        class Response:
            def __init__(self, body=b"", url=""):
                self.body, self.url = body, url

            def __enter__(self):
                return self

            def __exit__(self, *_):
                return False

            def read(self):
                return self.body

            def geturl(self):
                return self.url

        class Opener:
            def open(opener, request, timeout=None):  # noqa: N805 — a stand-in of urllib's opener
                if isinstance(request, str):
                    return Response(self.FORM.encode())
                self.sent.append((request.full_url, urllib.parse.parse_qs(request.data.decode())))
                landed, cookies = next(answer)
                jar.extend(type("Cookie", (), {"name": name, "value": value})() for name, value in cookies)
                return Response(url=landed)

        jar = []
        answer = iter(answers)
        with unittest.mock.patch.object(pt_module, "session_opener", lambda: jar.clear() or (Opener(), jar)), \
                unittest.mock.patch.object(ingest.sources.base, "RETRY_DELAYS", (0, 0)), \
                unittest.mock.patch.dict(os.environ, {"OBC_REFERENCE_PT_USER": "u@example.org",
                                                      "OBC_REFERENCE_PT_PASSWORD": "p"}):
            return self.source.sign_in()

    def test_the_login_posts_the_form_and_keeps_the_session_cookie(self):
        session = self.sign_in(("https://cdd.dgterritorio.gov.pt/", [("KC_RESTART", "k"), ("connect.sid", "s2")]))
        self.assertEqual(session, "connect.sid=s2")
        action, form = self.sent[0]
        self.assertEqual(action, "https://auth.cdd.dgterritorio.gov.pt/realms/dgterritorio/login-actions/"
                                 "authenticate?session_code=a&execution=b&client_id=aai-oidc-dgt")
        self.assertEqual((form["username"], form["password"]), (["u@example.org"], ["p"]))

    def test_a_login_that_lands_on_its_form_again_is_tried_again_and_then_refused(self):
        signed_in = ("https://cdd.dgterritorio.gov.pt/", [("connect.sid", "s2")])
        for refused in (("https://auth.cdd.dgterritorio.gov.pt/realms/dgterritorio/login-actions/x",
                         [("connect.sid", "s1")]),
                        ("https://cdd.dgterritorio.gov.pt/", [])):
            with self.subTest(refused):
                self.sent.clear()
                self.assertEqual(self.sign_in(refused, signed_in), "connect.sid=s2")
                self.sent.clear()
                with self.assertRaises(ingest.Refuse) as refusal:
                    self.sign_in(refused, refused, refused)
                self.assertEqual(len(self.sent), 3)
                self.assertIn("OBC_REFERENCE_PT_USER", str(refusal.exception))

    def test_a_search_over_the_sea_signs_in_nowhere_and_a_login_page_is_refused(self):
        ingest.sources.stac.http_get = lambda url, data=None, headers=None: b'{"features": [], "links": []}'
        with unittest.mock.patch.object(type(self.source), "sign_in", side_effect=AssertionError("signed in")):
            self.assertEqual(self.source.fetch((-9.9, 39.0, -9.8, 39.1), Path("/nonexistent")), [])
        ingest.sources.stac.http_get = lambda url, data=None, headers=None: b"<!DOCTYPE html><title>Sign in</title>"
        with self.assertRaises(ingest.Refuse) as refusal:
            self.source.files((-9.9, 39.0, -9.8, 39.1))
        self.assertIn("not a STAC answer", str(refusal.exception))

    def test_a_download_that_is_the_login_page_is_refused_and_not_kept(self):
        """The CDD answers an ended session with its login page, and a cached page would be
        read as a tile by every later run."""

        def download(url, path, optional=False, headers=None, what=None, listed=False, relink=None):
            self.sent.append(headers)
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"<!DOCTYPE html><title>Sign in</title>")
            return path

        ingest.sources.bulk.http_download = download
        with TemporaryDirectory() as directory, \
                unittest.mock.patch.object(type(self.source), "sign_in", return_value="connect.sid=s1"), \
                unittest.mock.patch.object(type(self.source), "files",
                                           return_value=[("a.tif", self.ITEM["assets"]["data"]["href"])]), \
                unittest.mock.patch.dict(os.environ, {"OBC_REFERENCE_PT_USER": "u", "OBC_REFERENCE_PT_PASSWORD": "p"}):
            with self.assertRaises(ingest.Refuse) as refusal:
                self.source.fetch((-7.62, 40.315, -7.605, 40.33), Path(directory))
            self.assertIn("login page", str(refusal.exception))
            self.assertFalse((Path(directory) / "a.tif").exists())
        self.assertEqual(self.sent, [{"Cookie": "connect.sid=s1"}])

    def test_a_file_of_the_catalogue_that_stays_404_is_retried_and_then_recorded(self):
        """A 404 of a listed file can be a server that is moving its files, so it gets the retries.
        After them, one file is a hole in the catalogue, and more stop the run."""

        attempts = []

        def gone():
            attempts.append(1)
            raise urllib.error.HTTPError("https://cdd/a", 404, "no", {}, io.BytesIO(b"NoSuchKey"))

        with unittest.mock.patch.object(ingest.sources.base, "RETRY_DELAYS", (0, 0)):
            self.assertIsNone(ingest.sources.base.with_retry(gone, "a", gone=(404,)))
            self.assertEqual(len(attempts), 3)
            with self.assertRaises(ingest.Refuse):
                ingest.sources.base.with_retry(gone, "a")
            self.assertEqual(len(attempts), 4, "any other file: a 404 is final")

        self.addCleanup(setattr, self.source, "missing", [])
        asked = []
        ingest.sources.bulk.http_download = lambda url, path, listed=False, **_: asked.append(listed)
        href = self.ITEM["assets"]["data"]["href"]
        with TemporaryDirectory() as directory, \
                unittest.mock.patch.object(type(self.source), "sign_in", return_value="connect.sid=s1"), \
                unittest.mock.patch.dict(os.environ, {"OBC_REFERENCE_PT_USER": "u", "OBC_REFERENCE_PT_PASSWORD": "p"}):
            box = (-7.62, 40.315, -7.605, 40.33)
            self.source.missing = []
            with unittest.mock.patch.object(type(self.source), "files", return_value=[("a.tif", href)]):
                self.assertEqual(self.source.fetch(box, Path(directory)), [])
            self.assertEqual((self.source.missing, asked), (["a.tif"], [True]))
            self.source.missing = []
            most = ingest.sources.base.MOST_MISSING
            with unittest.mock.patch.object(type(self.source), "files",
                                            return_value=[(f"{i}.tif", href) for i in range(most + 1)]):
                with self.assertRaises(ingest.Refuse) as refusal:
                    self.source.fetch(box, Path(directory))
            self.assertIn(f"does not hold {most + 1} files", str(refusal.exception))

    def test_each_retry_of_a_download_searches_again_for_a_new_link(self):
        """A CDD `href` answers one request, so a retry on the same `href` gets 403 and stops the run."""

        searches, opened = [], []

        def search(url, data=None, headers=None):
            searches.append(1)
            href = f"https://cdd.dgterritorio.gov.pt/dgt-be/v1/download/{len(searches)}"
            features = [] if len(searches) > self.found else [
                dict(self.ITEM, assets={"data": {"href": href}})]
            return json.dumps({"features": features, "links": []}).encode()

        class Opener:
            def open(opener, request, timeout=None):  # noqa: N805 — a stand-in of urllib's opener
                opened.append(request.full_url)
                raise urllib.error.HTTPError(request.full_url, 404, "no", {}, io.BytesIO(b"NoSuchKey"))

        ingest.sources.stac.http_get = search
        self.addCleanup(setattr, self.source, "missing", [])
        box = (-7.62, 40.315, -7.605, 40.33)
        with TemporaryDirectory() as directory, \
                unittest.mock.patch.object(ingest.sources.base, "OPENER", Opener()), \
                unittest.mock.patch.object(ingest.sources.base, "RETRY_DELAYS", (0, 0)), \
                unittest.mock.patch.object(type(self.source), "sign_in", return_value="connect.sid=s1"):
            self.found, self.source.missing = 3, []
            self.assertEqual(self.source.fetch(box, Path(directory)), [])
            self.assertEqual([url.rsplit("/", 1)[1] for url in opened], ["1", "2", "3"])
            self.assertEqual(self.source.missing, [f"{self.ITEM['id']}.tif"])

            searches.clear()
            self.found = 1
            with self.assertRaises(ingest.Refuse) as refusal:
                self.source.fetch(box, Path(directory))
            self.assertIn("does not name", str(refusal.exception))

            # The session goes only to the DGT's hosts, whatever a later search names.
            searches.clear()
            opened.clear()
            self.found = 3
            ingest.sources.stac.http_get = lambda *a, **kw: search(*a, **kw).replace(
                b"cdd.dgterritorio.gov.pt", b"cdd.example.com") if searches else search(*a, **kw)
            with self.assertRaises(ingest.Refuse) as refusal:
                self.source.fetch(box, Path(directory))
            self.assertIn("cdd.example.com", str(refusal.exception))
            self.assertEqual(len(opened), 1)


class RangeHandler(SimpleHTTPRequestHandler):
    """A static file server that answers byte ranges, which is what a COG reader needs."""

    def log_message(self, *args):
        pass

    def do_GET(self):  # noqa: N802
        path = Path(self.translate_path(self.path))
        if not path.is_file():
            self.send_error(404, "no such square")
            return
        body = path.read_bytes()
        asked = self.headers.get("Range")
        if not asked:
            self.send_response(200)
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Accept-Ranges", "bytes")
            self.end_headers()
            self.wfile.write(body)
            return
        first, _, last = asked.removeprefix("bytes=").partition("-")
        start = int(first)
        stop = int(last) if last else len(body) - 1
        chunk = body[start:stop + 1]
        self.send_response(206)
        self.send_header("Content-Range", f"bytes {start}-{start + len(chunk) - 1}/{len(body)}")
        self.send_header("Content-Length", str(len(chunk)))
        self.send_header("Accept-Ranges", "bytes")
        self.end_headers()
        self.wfile.write(chunk)


class SharedZipWindows(TempCase):
    """Madeira's rasters are in one zip: one download a prepare, and a window of it for each tile."""

    def test_the_tiles_of_a_prepare_download_the_zip_once_and_read_their_own_window(self):
        (lo_x, lo_y, hi_x, hi_y), _ = ingest.sources.protocols.projected_box(BOX, 32632)
        raster = self.inputs / "island.tif"
        with rasterio.open(raster, "w", driver="GTiff", width=600, height=600, count=1, dtype="float32",
                           crs=CRS.from_epsg(32632), nodata=-9999.0,
                           transform=Affine(5, 0, round(lo_x) - 500, 0, -5, round(hi_y) + 500)) as dst:
            dst.write(np.full((600, 600), 1234.0, dtype="float32"), 1)
        served = self.inputs / "island.zip"
        with zipfile.ZipFile(served, "w") as bundle:
            bundle.write(raster, "island.tif")
        source = ingest.sources.cog.SharedZip("xx", "Nowhere", "MDT 5 m", 5.0, "CC0", "EGM2008",
                                              base=f"file://{served}", epsg=32632)
        source.shared = self.root / "shared"
        downloads = []
        real = ingest.sources.cog.http_download
        self.addCleanup(setattr, ingest.sources.cog, "http_download", real)
        ingest.sources.cog.http_download = lambda *a, **kw: downloads.append(a) or real(*a, **kw)

        for tile in ("a", "b"):
            cut = source.fetch(BOX, self.root / tile)
            self.assertEqual(len(cut), 1)
            with rasterio.open(cut[0]) as src:
                self.assertLess(src.width * src.height, 600 * 600)
        self.assertEqual(len(downloads), 1)
        self.assertEqual(source.fetch((6.0, 45.0, 6.001, 45.001), self.root / "c"), [])

    def test_a_download_that_is_not_a_zip_is_refused_and_deleted(self):
        served = self.inputs / "island.zip"
        served.write_bytes(b"<!DOCTYPE html><title>Maintenance</title>")
        source = ingest.sources.cog.SharedZip("xx", "Nowhere", "MDT 5 m", 5.0, "CC0", "EGM2008",
                                              base=f"file://{served}", epsg=32632)
        source.shared = self.root / "shared"
        with unittest.mock.patch.object(ingest.sources.base, "RETRY_DELAYS", ()), \
                self.assertRaises(ingest.Refuse) as refusal:
            source.fetch(BOX, self.root / "a")
        self.assertIn("not a .zip file", str(refusal.exception))
        self.assertFalse((self.root / "shared" / "xx" / "island.zip").exists())


class RemoteWindows(TempCase):
    """Austria's squares are 7.7 GB each, so the box's window is read and nothing else.

    The squares are served over real HTTP from a thread, because the two things worth
    holding here are what the adapter does with a 404 and what it caches a cut under, and
    both of those are HTTP behaviour.
    """

    BOX = (12.68, 47.067, 12.6827, 47.0687)
    #: A second box a few hundred metres away, in the same 50 km square. A cache keyed on
    #: the square alone would hand this one the first box's heights, which is the bug this
    #: class exists for.
    OTHER = (12.6850, 47.0700, 12.6877, 47.0717)

    def setUp(self):
        super().setUp()
        self.served = self.root / "served"
        self.served.mkdir()
        handler = partial(RangeHandler, directory=str(self.served))
        self.httpd = serve(self, handler)
        self.source = ingest.sources.cog.CogGrid(
            "xx", "Nowhere", "DTM 1 m", 1.0, "CC BY 4.0", "DHHN2016",
            base=f"http://127.0.0.1:{self.httpd.server_address[1]}/",
            name="tile_{north}_{east}.tif", epsg=3035, tile_m=50000)

    def serve_square(self, *boxes):
        """The one grid square those boxes share, holding a patch that covers them all."""

        names = {name for box in boxes for name, _ in self.source.urls(box)}
        self.assertEqual(len(names), 1, f"the boxes must share one square, not {names}")
        name = names.pop()
        corners = [ingest.sources.protocols.projected_box(box, 3035)[0] for box in boxes]
        lo_x = min(corner[0] for corner in corners) - 200
        lo_y = min(corner[1] for corner in corners) - 200
        hi_x = max(corner[2] for corner in corners) + 200
        hi_y = max(corner[3] for corner in corners) + 200
        width, height = round(hi_x - lo_x), round(hi_y - lo_y)
        heights = (np.arange(width * height, dtype="float32") % 3000).reshape(height, width)
        with rasterio.open(self.served / name, "w", driver="GTiff", width=width, height=height,
                           count=1, dtype="float32", crs=CRS.from_epsg(3035), nodata=-9999.0,
                           transform=Affine(1, 0, round(lo_x), 0, -1, round(hi_y))) as dst:
            dst.write(heights, 1)
        return name, (width, height)

    def test_only_the_window_the_box_needs_comes_out_of_a_square(self):
        """The window carries a pixel of margin and keeps the square's own transform."""

        name, (width, height) = self.serve_square(self.BOX)
        (lo_x, lo_y, hi_x, hi_y), _ = ingest.sources.protocols.projected_box(self.BOX, 3035)
        cut = self.source.fetch(self.BOX, self.root / "work")
        self.assertEqual(len(cut), 1)
        with rasterio.open(cut[0]) as src:
            self.assertEqual(src.crs, CRS.from_epsg(3035))
            self.assertLess(src.width * src.height, width * height)
            self.assertEqual(src.res, (1.0, 1.0))
            # The margin means the window reaches past the box on every side.
            self.assertLessEqual(src.bounds.left, lo_x)
            self.assertGreaterEqual(src.bounds.right, hi_x)
            self.assertLessEqual(src.bounds.bottom, lo_y)
            self.assertGreaterEqual(src.bounds.top, hi_y)

        # The cut is cached, so a second run of the same box asks the server nothing: the
        # square is gone and the server is stopped, and the cut still comes back.
        (self.served / name).unlink()
        self.httpd.shutdown()
        self.assertEqual(self.source.fetch(self.BOX, self.root / "work"), cut)

    def test_a_second_box_in_one_square_gets_its_own_heights(self):
        """The cut is cached under the square *and* the box. Keyed on the square alone,
        the second box in a 50 km square silently reads the first box's heights."""

        self.serve_square(self.BOX, self.OTHER)
        work = self.root / "work"
        here = self.source.fetch(self.BOX, work)
        there = self.source.fetch(self.OTHER, work)
        self.assertNotEqual(here, there)
        with rasterio.open(here[0]) as one, rasterio.open(there[0]) as two:
            self.assertNotEqual(one.bounds, two.bounds)
            for bounds, box in ((one.bounds, self.BOX), (two.bounds, self.OTHER)):
                (lo_x, lo_y, hi_x, hi_y), _ = ingest.sources.protocols.projected_box(box, 3035)
                self.assertLessEqual(bounds.left, lo_x)
                self.assertGreaterEqual(bounds.right, hi_x)

    def test_a_square_that_is_not_published_is_a_coverage_edge(self):
        """404 is the country's edge. A box covered by nothing is empty, not a fault: a
        per-tile run over the country's box meets one at every corner."""

        self.assertEqual(self.source.fetch(self.BOX, self.root / "work"), [])

    def test_a_server_fault_is_not_mistaken_for_a_coverage_edge(self):
        """A 500 or a reset must not become a silent hole in the archive."""

        class Broken(SimpleHTTPRequestHandler):
            def do_GET(self):  # noqa: N802
                self.send_error(500, "upstream is down")

            def log_message(self, *args):
                pass

        broken = serve(self, Broken)
        self.source.base = f"http://127.0.0.1:{broken.server_address[1]}/"

        real = ingest.sources.base.RETRY_DELAYS
        ingest.sources.base.RETRY_DELAYS = ()
        self.addCleanup(setattr, ingest.sources.base, "RETRY_DELAYS", real)
        with self.assertRaises(ingest.Refuse) as refusal:
            self.source.fetch(self.BOX, self.root / "work")
        self.assertIn("500", str(refusal.exception))


class EnglandSquares(TempCase):
    """England's 5 km squares: one download a prepare each, spaced, and read by windows."""

    def test_each_square_is_downloaded_once_and_an_empty_zip_is_no_coverage(self):
        # The box crosses easting 530 000, from TF2510, which the agency answers with an empty
        # zip, into TF3010, which it names TF31sw.
        box = (-0.0850, 52.6980, -0.0700, 52.7020)
        raster = self.inputs / "TF31sw_DTM_1m.tif"
        with rasterio.open(raster, "w", driver="GTiff", width=5000, height=5000, count=1, dtype="float32",
                           crs=CRS.from_epsg(27700), nodata=-3.4028235e38,
                           transform=Affine(1, 0, 530000, 0, -1, 315000)) as dst:
            dst.write(np.full((5000, 5000), 3.5, dtype="float32"), 1)
        with zipfile.ZipFile(self.inputs / "TF3010", "w") as bundle:
            bundle.write(raster, "TF31sw_DTM_1m.tif")
            bundle.writestr("TF31sw_DTM_1m.tif.xml", "<metadata/>")
        zipfile.ZipFile(self.inputs / "TF2510", "w").close()

        source = gb_module.SquareZips("gb-eng", "England", "p", 1.0, "l", "Ordnance Datum Newlyn",
                                      base=f"file://{self.inputs}/")
        source.shared = self.root / "shared"
        asked = []
        real = gb_module.http_download
        self.addCleanup(setattr, gb_module, "http_download", real)
        gb_module.http_download = lambda url, *a, **kw: asked.append((url, time.monotonic())) or real(url, *a, **kw)
        self.addCleanup(setattr, gb_module, "GAP", gb_module.GAP)
        gb_module.GAP = 0.3

        for tile in ("a", "b"):
            cuts = source.fetch(box, self.root / tile)
            self.assertTrue(cuts)
            for cut in cuts:
                with rasterio.open(cut) as src:
                    self.assertEqual(float(src.read(1).max()), 3.5)
        self.assertEqual(sorted(Path(url).name for url, _ in asked), ["TF2510", "TF3010"])
        # File times come from the kernel's coarse clock, a few milliseconds behind.
        self.assertGreater(abs(asked[1][1] - asked[0][1]), 0.25)
        folder = source.shared / "gb-eng"
        self.assertEqual(sorted(path.name for path in folder.iterdir() if path.name not in ("lock", "asked", "pace")),
                         ["TF2510.none", "TF3010.tif"])

        # A zip that another host left in the folder is read and not asked for.
        (folder / "TF3010.tif").unlink()
        (self.inputs / "TF3010").rename(folder / "TF3010.zip")
        gb_module.http_download = lambda *a, **kw: self.fail("the row asked the server")
        self.assertTrue(source.fetch(box, self.root / "c"))
        self.assertEqual(sorted(path.name for path in folder.iterdir() if path.name not in ("lock", "asked", "pace")),
                         ["TF2510.none", "TF3010.tif"])

    def test_a_429_stops_every_later_download_of_the_prepare(self):
        asked = []

        class Refusing(SimpleHTTPRequestHandler):
            def do_GET(self):
                asked.append(self.path)
                self.send_error(429)

            def log_message(self, *args):
                pass

        server = serve(self, Refusing)
        source = gb_module.SquareZips("gb-eng", "England", "p", 1.0, "l", "Ordnance Datum Newlyn",
                                      base=f"http://127.0.0.1:{server.server_address[1]}/")
        source.shared = self.root / "shared"
        box = (-0.0400, 52.6980, -0.0300, 52.7020)  # in TF3010 alone
        with self.assertRaises(ingest.sources.base.Stopped):
            source.fetch(box, self.root / "a")
        with self.assertRaises(ingest.Refuse) as refusal:
            source.fetch(box, self.root / "b")
        self.assertIn("is deleted", str(refusal.exception))
        self.assertEqual(asked, ["/TF3010"])

    def test_a_square_outside_england_is_not_asked_and_a_404_inside_is_refused(self):
        asked = []

        class Absent(SimpleHTTPRequestHandler):
            def do_GET(self):
                asked.append(self.path)
                self.send_error(404)

            def log_message(self, *args):
                pass

        server = serve(self, Absent)
        source = gb_module.SquareZips("gb-eng", "England", "p", 1.0, "l", "Ordnance Datum Newlyn",
                                      base=f"http://127.0.0.1:{server.server_address[1]}/")
        source.shared = self.root / "shared"
        # In OV7565, North Sea east of the NZ square.
        self.assertEqual(source.fetch((0.8000, 54.9500, 0.8100, 54.9550), self.root / "a"), [])
        self.assertEqual(asked, [])
        with self.assertRaises(ingest.Refuse):
            source.fetch((-0.0400, 52.6980, -0.0300, 52.7020), self.root / "b")  # TF3010
        self.assertEqual(asked, ["/TF3010"])


class Busy(unittest.TestCase):
    """A gateway that answers a burst with "wait a bit" on a 200 is waited for, not refused."""

    def test_the_kartverket_overuse_answer_is_retried(self):
        with rasterio.MemoryFile() as memory:
            with memory.open(driver="GTiff", width=2, height=2, count=1, dtype="float32",
                             crs="EPSG:25833", transform=Affine(1, 0, 0, 0, -1, 0)) as dst:
                dst.write(np.full((2, 2), 7.0, dtype="float32"), 1)
            raster = memory.read()
        answers = [b'<?xml version="1.0"?><ServiceExceptionReport><ServiceException> [99][Interceptor] '
                   b"Overforbruk p\xe5 kort tid. Vent litt, pr\xf8v igjen. (1) </ServiceException>"
                   b"</ServiceExceptionReport>", raster]

        class Gateway(SimpleHTTPRequestHandler):
            def do_GET(self):
                body = answers.pop(0)
                self.send_response(200)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *args):
                pass

        server = serve(self, Gateway)
        with unittest.mock.patch.object(ingest.sources.base, "RETRY_DELAYS", (0,)):
            body = ingest.sources.protocols.raster_bytes(f"http://127.0.0.1:{server.server_address[1]}/", "no box")
        self.assertEqual(body, raster)
        self.assertEqual(answers, [])


class Slovakia(unittest.TestCase):
    """The one service of ellipsoidal heights, and the one envelope stated northing first."""

    def test_the_envelope_is_read_back_easting_first_and_one_in_label_order_is_refused(self):
        def answer(lower, upper):
            ingest.sources.protocols.http_get = lambda url, what=None: (
                f'<gml:Envelope axisLabels="E N"><gml:lowerCorner>{lower}</gml:lowerCorner>'
                f'<gml:upperCorner>{upper}</gml:upperCorner>').encode()

        self.addCleanup(setattr, ingest.sources.protocols, "http_get", ingest.sources.protocols.http_get)
        answer("5289631.0 191148.0", "5497220.0 614666.0")
        self.assertEqual(ingest.SOURCES["sk"].describe(), (191148.0, 5289631.0, 614666.0, 5497220.0))
        answer("191148.0 5289631.0", "614666.0 5497220.0")
        with self.assertRaises(ingest.Refuse):
            ingest.SOURCES["sk"].describe()

    def test_the_quasigeoid_is_taken_off_every_height_and_no_void(self):
        with TemporaryDirectory() as directory:
            grid = Path(directory) / "geoid.tif"
            with rasterio.open(grid, "w", driver="GTiff", width=60, height=30, count=1, dtype="float32",
                               crs="EPSG:4937", transform=Affine(0.1, 0, 17.0, 0, -0.1, 50.5)) as dst:
                dst.write(np.full((30, 60), 42.5, dtype="float32"), 1)
            heights = np.full((20, 20), 2697.0, dtype="float32")
            heights[3, 4] = -9999.0
            with rasterio.MemoryFile() as memory:
                with memory.open(driver="GTiff", width=20, height=20, count=1, dtype="float32",
                                 nodata=-9999.0, crs="EPSG:3046",
                                 transform=Affine(1, 0, 436382, 0, -1, 5446592)) as dst:
                    dst.write(heights, 1)
                body = sk_module.minus_geoid(memory.read(), grid)
            with rasterio.MemoryFile(body) as memory, memory.open() as src:
                moved = src.read(1)
                self.assertEqual(src.nodata, -9999.0)
        self.assertEqual(moved[3, 4], -9999.0)
        self.assertAlmostEqual(float(moved[0, 0]), 2654.5, places=3)


class FrenchBil(unittest.TestCase):
    """France is served as the band alone, so the adapter builds the GeoTIFF around it."""

    def setUp(self):
        self.source = ingest.SOURCES["fr"]
        self.px, self.py = 1858, 1781
        real = fr_module.http_get
        self.addCleanup(lambda: setattr(fr_module, "http_get", real))

    def answer(self, body):
        def get(url, what=None, turn=None):
            if turn:
                turn()
            return body

        fr_module.http_get = get

    def test_the_raw_float32_band_becomes_a_placed_geotiff(self):
        """The bytes carry no header, so the size and the box the request stated place them."""

        # A plausible alpine range, so the only void in the raster is IGN's.
        ramp = np.arange(self.py * self.px, dtype="<f4") % 250_000 / 100.0
        heights = ramp.reshape(self.py, self.px).astype("<f4")
        heights[100, 100:104] = (-99999.0, -72311.1, -4712.3, -400.0)
        self.answer(heights.tobytes())

        with TemporaryDirectory() as directory:
            path = self.source.fetch(BOX, Path(directory))[0]
            with rasterio.open(path) as src:
                self.assertEqual((src.width, src.height), (self.px, self.py))
                self.assertEqual(src.crs, ingest.WGS84)
                self.assertIsNone(src.nodata)
                west, south, east, north = src.bounds
                self.assertAlmostEqual(west, BOX[0], places=9)
                self.assertAlmostEqual(north, BOX[3], places=9)
                self.assertAlmostEqual(east, BOX[2], places=9)
                self.assertAlmostEqual(south, BOX[1], places=9)
                # Row 0 of the answer is the north edge, which is where a GeoTIFF wants it.
                self.assertEqual(src.read(1)[0, 0], heights[0, 0])

            # IGN blends its void into the heights at the edge of its coverage: −400 m passes the
            # plausible range, so the row voids every height within 10 m of an implausible value.
            blend = math.ceil(self.source.blend_m / self.source.resolution_m)
            values, _, _, _, voided = ingest.read_source(path, None, self.source.void, blend)
            self.assertEqual(values[100, 103], ingest.VOID)
            self.assertTrue((values[90:111, 90:113] == ingest.VOID).all())
            self.assertAlmostEqual(voided, 21 * 23 / (self.px * self.py), places=9)

    def test_an_answer_that_is_not_the_band_is_refused_with_what_came_back(self):
        """A WMS answers an error as XML with a 200, so the length is the only tell."""

        self.answer(b'<?xml version="1.0"?><ServiceExceptionReport>'
                    b'<ServiceException code="LayerNotDefined">gone</ServiceException>')
        with TemporaryDirectory() as directory:
            with self.assertRaises(ingest.Refuse) as refusal:
                self.source.fetch(BOX, Path(directory))
        message = str(refusal.exception)
        self.assertIn(f"{self.px}x{self.py} float32", message)
        self.assertIn("LayerNotDefined", message)

    def test_the_requests_of_all_blocks_start_more_than_a_second_apart(self):
        """IGN states 1 request per second, and the blocks of a prepare are processes that share a folder."""

        self.answer(np.zeros((self.py, self.px), "<f4").tobytes())
        waits = []
        self.addCleanup(setattr, self.source, "shared", None)
        sleep = unittest.mock.patch.object(ingest.sources.base.time, "sleep", waits.append)
        with TemporaryDirectory() as directory, sleep:
            self.source.shared = Path(directory)
            self.source.request(BOX)
            self.source.request(BOX)
        self.assertEqual(len(waits), 1)
        self.assertGreater(waits[0], 1.1)

    def test_the_request_asks_for_bil_with_the_box_latitude_first(self):
        """WMS 1.3.0 on a geographic CRS states the box latitude first, and a swapped box
        answers with terrain from somewhere else entirely."""

        _, values = query(self.source.url(BOX))
        self.assertEqual(values["format"], ["image/x-bil;bits=32"])
        self.assertEqual(values["crs"], ["EPSG:4326"])
        self.assertEqual(values["bbox"], [f"{BOX[1]},{BOX[0]},{BOX[3]},{BOX[2]}"])
        self.assertEqual((values["width"], values["height"]), ([str(self.px)], [str(self.py)]))


class BulkArchives(unittest.TestCase):
    """A bulk product arrives as a zip of tiles, and only the rasters come out of it."""

    def bundle(self, directory, members):
        path = Path(directory) / "state.zip"
        with zipfile.ZipFile(path, "w") as bundle:
            for name, body in members.items():
                bundle.writestr(name, body)
        return path

    def test_only_the_rasters_are_taken_out_and_the_rest_is_left(self):
        with TemporaryDirectory() as directory:
            archive = self.bundle(directory, {
                "dgm/tile_01.tif": b"II*\x00 not really a tiff",
                "dgm/tile_01.asc": b"ncols 2",
                "readme.txt": b"licence",
                "dgm/thumb.png": b"\x89PNG",
            })
            out = Path(directory) / "unpacked"
            rasters = ingest.sources.base.unpack(archive, out)
            self.assertEqual([path.relative_to(out).as_posix() for path in rasters],
                             ["dgm/tile_01.tif"])
            self.assertFalse((out / "readme.txt").exists())
            # A `.asc` grid names no CRS, and the tail cannot place one, so it stays in.
            self.assertFalse((out / "dgm" / "tile_01.asc").exists())

    def test_a_member_that_reaches_outside_the_directory_is_refused(self):
        """A zip can name `../../etc/x.tif`, and unpacking it would write there."""

        with TemporaryDirectory() as directory:
            archive = self.bundle(directory, {"../../escaped.tif": b"II*\x00"})
            with self.assertRaises(ingest.Refuse) as refusal:
                ingest.sources.base.unpack(archive, Path(directory) / "unpacked")
            self.assertIn("reaches outside", str(refusal.exception))

    def test_a_bulk_source_downloads_unpacks_and_caches(self):
        """`files` is the whole adapter; the download, the unpack and the cache are shared."""

        class Fake(ingest.sources.bulk.BulkSource):
            def files(self, bbox):
                return [("state.zip", f"file://{self.served}")]

        with TemporaryDirectory() as directory:
            served = self.bundle(directory, {"dgm/tile_01.tif": b"II*\x00", "readme.txt": b"x"})
            source = Fake("xx", "Nowhere", "DGM 1 m", 1.0, "CC BY 4.0", "DHHN2016")
            source.served = served
            work = Path(directory) / "work"
            rasters = source.fetch((0, 0, 1, 1), work)
            self.assertEqual([path.name for path in rasters], ["tile_01.tif"])

            # The cache: the second run reads the downloaded zip and fetches nothing.
            served.unlink()
            self.assertEqual(source.fetch((0, 0, 1, 1), work), rasters)

    def test_a_row_takes_only_the_members_it_names(self):
        """Thuringia's zips hold each tile as a GeoTIFF and as an XYZ grid; the grid has no CRS."""

        class Fake(ingest.sources.bulk.BulkSource):
            members = ingest.sources.base.RASTER_SUFFIXES

            def files(self, bbox):
                return [("state.zip", f"file://{self.served}")]

        with TemporaryDirectory() as directory:
            source = Fake("xx", "Nowhere", "DGM 1 m", 1.0, "CC BY 4.0", "DHHN2016")
            source.served = self.bundle(directory, {"tile.tif": b"II*\x00", "tile.xyz": b"1 2 3"})
            rasters = source.fetch((0, 0, 1, 1), Path(directory) / "work")
            self.assertEqual([path.name for path in rasters], ["tile.tif"])

    def test_a_download_shorter_than_its_content_length_is_refused_and_not_kept(self):
        class Short(SimpleHTTPRequestHandler):
            def do_GET(self):  # noqa: N802
                self.send_response(200)
                self.send_header("Content-Length", "100")
                self.end_headers()
                self.wfile.write(b"x" * 40)
                self.close_connection = True

            def log_message(self, *args):
                pass

        real = ingest.sources.base.RETRY_DELAYS
        ingest.sources.base.RETRY_DELAYS = ()
        self.addCleanup(setattr, ingest.sources.base, "RETRY_DELAYS", real)
        server = serve(self, Short)
        with TemporaryDirectory() as directory:
            path = Path(directory) / "state.zip"
            with self.assertRaises(ingest.Refuse) as refusal:
                ingest.sources.base.http_download(f"http://127.0.0.1:{server.server_address[1]}/z", path)
            self.assertIn("40 of the 100 bytes", str(refusal.exception))
            self.assertEqual(list(Path(directory).iterdir()), [])

    def test_a_download_that_is_a_web_page_is_retried_and_then_refused(self):
        """A server that is down can answer each file with an HTML page and a 200."""

        calls = []

        class Down(SimpleHTTPRequestHandler):
            def do_GET(self):  # noqa: N802
                calls.append(self.path)
                self.send_response(200)
                self.end_headers()
                self.wfile.write(b"<!DOCTYPE html><title>nicht verfuegbar</title>")

            def log_message(self, *args):
                pass

        server = serve(self, Down)
        for name in ("tile.zip", "tile.tif", "tile.xyz"):
            with self.subTest(name), TemporaryDirectory() as directory, \
                    unittest.mock.patch.object(ingest.sources.base, "RETRY_DELAYS", (0,)):
                calls.clear()
                with self.assertRaises(ingest.Refuse) as refusal:
                    ingest.sources.base.http_download(f"http://127.0.0.1:{server.server_address[1]}/{name}",
                                                      Path(directory) / name)
                self.assertIn(f"not a {Path(name).suffix} file", str(refusal.exception))
                self.assertEqual(len(calls), 2, "the page is retried like a fault of the server")
                self.assertEqual(list(Path(directory).iterdir()), [])

    def test_a_text_grid_is_not_empty_a_page_or_an_error_and_an_ascii_grid_starts_with_its_header(self):
        check = ingest.sources.base.check_format
        with TemporaryDirectory() as directory:
            part = Path(directory) / "part"
            for name, body, ok in (("t.xyz", b"612000.5 5562000.5 301.2\n", True), ("t.xyz", b"", False),
                                   ("t.xyz", b'{"error": "down"}', False), ("t.xyz", b"x;y;z\n1;2;3\n", True),
                                   ("t.asc", b"NCOLS 1000\n", True),
                                   ("t.asc", b"Service unavailable", False)):
                with self.subTest(name=name, body=body):
                    part.write_bytes(body)
                    if ok:
                        check(part, name)
                    else:
                        self.assertRaises(OSError, check, part, name)

    def test_the_first_file_that_fails_starts_no_other_file_of_the_block(self):
        class Fake(ingest.sources.bulk.BulkSource):
            def files(self, bbox):
                return [(name, f"https://example.org/{name}") for name in ("a.zip", "b.zip", "c.zip")]

        asked = []

        def download(url, path, **_):
            asked.append(path.name)
            raise ingest.Refuse(f"{path.name}: down")

        with TemporaryDirectory() as directory, \
                unittest.mock.patch.object(ingest.sources.bulk, "PARALLEL_REQUESTS", 1), \
                unittest.mock.patch.object(ingest.sources.bulk, "http_download", download):
            source = Fake("xx", "Nowhere", "DGM 1 m", 1.0, "CC BY 4.0", "DHHN2016")
            with self.assertRaises(ingest.Refuse):
                source.fetch((0, 0, 1, 1), Path(directory) / "work")
        self.assertEqual(asked, ["a.zip"])

    def test_an_archive_with_no_raster_says_so(self):
        with TemporaryDirectory() as directory:
            archive = self.bundle(directory, {"readme.txt": b"licence only"})
            with self.assertRaises(ingest.Refuse):
                ingest.sources.base.unpack(archive, Path(directory) / "unpacked")
            # A grid of files publishes such a zip at the state's edge: paperwork, no heights.
            self.assertEqual(ingest.sources.base.unpack(archive, Path(directory) / "edge", optional=True), [])


class Registry(unittest.TestCase):
    def test_a_fault_of_the_server_is_retried_whatever_status_it_rides_on(self):
        """`NoApplicableCode` is the server's own fault; the LGL WCS sends it as a 404 while
        it is overloaded, and the IGN WMS sends a 408 or `LayerNotDefined`. A country run must
        outlive that rather than refuse."""

        for status, fault in ((404, b'<ows:ExceptionReport><ows:Exception exceptionCode='
                                    b'"NoApplicableCode"/></ows:ExceptionReport>'),
                              (408, b"<h1>408 Request Time-out</h1>"),
                              (400, b'<ServiceException code="LayerNotDefined">Layer unknown'
                                    b'</ServiceException>')):
            with self.subTest(status):
                self.assert_retried(status, fault)

    def assert_retried(self, status, fault):
        calls = []

        class Flaky(SimpleHTTPRequestHandler):
            def do_GET(self):  # noqa: N802
                calls.append(self.headers.get("Accept-Encoding"))
                body = fault if len(calls) == 1 else b"II*\x00ok"
                self.send_response(status if len(calls) == 1 else 200)
                # As nginx does by content type: the fault and the raster alike.
                if "gzip" in self.headers.get("Accept-Encoding", ""):
                    body = gzip.compress(body)
                    self.send_header("Content-Encoding", "gzip")
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *args):
                pass

        flaky = serve(self, Flaky)
        real = ingest.sources.base.RETRY_DELAYS
        ingest.sources.base.RETRY_DELAYS = (0,)
        self.addCleanup(setattr, ingest.sources.base, "RETRY_DELAYS", real)

        turns = []
        body = ingest.sources.base.http_get(f"http://127.0.0.1:{flaky.server_address[1]}/x", what="flaky",
                                            turn=lambda: turns.append(len(calls)))
        self.assertEqual(body, b"II*\x00ok")
        self.assertEqual(calls, ["gzip", "gzip"])
        self.assertEqual(turns, [0, 1], "the retry waits its turn too")

    def test_a_body_the_server_cuts_short_is_retried(self):
        attempts = []

        def attempt():
            attempts.append(1)
            if len(attempts) == 1:
                raise http.client.IncompleteRead(b"", 11308800)
            return b"ok"

        real = ingest.sources.base.RETRY_DELAYS
        ingest.sources.base.RETRY_DELAYS = (0,)
        self.addCleanup(setattr, ingest.sources.base, "RETRY_DELAYS", real)

        self.assertEqual(ingest.sources.base.with_retry(attempt, "short"), b"ok")
        self.assertEqual(len(attempts), 2)

    def serve_truncated_then_valid(self):
        """A server that answers a tiled TIFF with a truncated tile, then the valid TIFF; no retry
        waits. It returns the URL, the valid TIFF and the answers not yet sent."""

        with rasterio.MemoryFile() as memory:
            with memory.open(driver="GTiff", width=64, height=64, count=1, dtype="float32",
                             tiled=True, blockxsize=32, blockysize=32, crs="EPSG:4326",
                             transform=Affine(0.001, 0, 0, 0, -0.001, 51)) as dst:
                dst.write(np.ones((1, 64, 64), dtype="float32"))
            valid = memory.read()
        answers = [valid[:-1000], valid]

        class Truncated(SimpleHTTPRequestHandler):
            def do_GET(self):  # noqa: N802
                body = answers.pop(0)
                self.send_response(200)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *args):
                pass

        server = serve(self, Truncated)
        real = ingest.sources.base.RETRY_DELAYS
        ingest.sources.base.RETRY_DELAYS = (0,)
        self.addCleanup(setattr, ingest.sources.base, "RETRY_DELAYS", real)
        return f"http://127.0.0.1:{server.server_address[1]}/tile.tif", valid, answers

    def test_a_tiff_with_a_truncated_tile_is_retried_and_never_returned(self):
        """A service can answer a 200 with a whole body whose header opens and whose tile is cut
        short; only the read of that block fails, so the fetch has to read every block."""

        url, valid, answers = self.serve_truncated_then_valid()
        body = ingest.sources.protocols.raster_bytes(url, "cut")
        self.assertEqual(body, valid)
        self.assertEqual(answers, [])

    def test_a_downloaded_tiff_with_a_truncated_tile_is_retried_and_never_kept(self):
        url, _, answers = self.serve_truncated_then_valid()
        with TemporaryDirectory() as directory:
            path = Path(directory) / "tile.tif"
            self.assertEqual(ingest.sources.base.http_download(url, path), path)
            with rasterio.open(path) as src:
                self.assertTrue((src.read(1) == 1).all())
            self.assertEqual(list(Path(directory).iterdir()), [path])
        self.assertEqual(answers, [])

    def test_a_service_that_answers_xml_instead_of_a_raster_is_refused_by_name(self):
        """Out of coverage, renamed, or down: every one of them arrives as a 200 and XML."""

        real = ingest.sources.protocols.http_get
        self.addCleanup(lambda: setattr(ingest.sources.protocols, "http_get", real))
        ingest.sources.protocols.http_get = (
            lambda url, **kw: b"<ExceptionReport>no such coverage</ExceptionReport>")
        with self.assertRaises(ingest.Refuse) as refusal:
            ingest.SOURCES["de-nw"].request(BOX)
        self.assertIn("no such coverage", str(refusal.exception))

    def test_every_registered_source_is_ranked(self):
        """A key that is not in `PRIORITY` ranks last, which is a silent demotion."""

        self.assertEqual([key for key in ingest.SOURCES if key not in ingest.PRIORITY], [])

    def test_every_registered_source_states_a_vertical_datum(self):
        """The archive is orthometric metres, so a source whose datum nobody wrote down
        cannot be held to it."""

        for key, source in ingest.SOURCES.items():
            with self.subTest(key):
                self.assertTrue(source.vertical_datum)
                self.assertTrue(source.attribution and source.licence and source.product)
                self.assertEqual(len(source.extent), 4, "data/sources.toml states the box of the row")
        for datum in ("", "NAD83 ellipsoidal heights", "Mystery Height 1997"):
            with self.subTest(datum):
                with self.assertRaises(ingest.Refuse):
                    ingest.Source("x", "Nowhere", "p", 1.0, "l", datum)

    def test_a_source_with_no_adapter_names_the_variable_of_its_delivery(self):
        manual = ingest.sources.ManualSource(
            "xx", "Nowhere", "p", 1.0, "l", "NAP",
            why="the service needs a token")
        with self.assertRaises(ingest.Refuse) as refusal:
            manual.fetch(BOX, Path("/nonexistent"))
        self.assertIn("the service needs a token", str(refusal.exception))
        self.assertIn("OBC_REFERENCE_XX_INPUT", str(refusal.exception))


if __name__ == "__main__":
    unittest.main()
