"""The ASIG cursor is the last received id, including unmapped polygons."""

import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tools.trailview import asig


def document(marks):
    return f'<kml xmlns="{asig.KML[1:-1]}"><Document><Folder><name>survey</name>{marks}</Folder></Document></kml>'.encode()


def mark(fid, value):
    return f"""<Placemark id="survey.{fid}"><ExtendedData><SchemaData>
      <SimpleData name="ogc_fid">{fid}</SimpleData><SimpleData name="cover">{value}</SimpleData>
    </SchemaData></ExtendedData><MultiGeometry><Point><coordinates>3,3</coordinates></Point>
      <Polygon><outerBoundaryIs><LinearRing><coordinates>0,0 6,0 6,6 0,6 0,0</coordinates></LinearRing></outerBoundaryIs>
      <innerBoundaryIs><LinearRing><coordinates>1,1 1,2 2,2 2,1 1,1</coordinates></LinearRing></innerBoundaryIs></Polygon>
      <Polygon><outerBoundaryIs><LinearRing><coordinates>7,7 8,7 8,8 7,7</coordinates></LinearRing></outerBoundaryIs></Polygon>
    </MultiGeometry></Placemark>"""


class Asig(unittest.TestCase):
    def test_short_pages_keep_whole_polygons_and_resume_after_unmapped_ids(self):
        source = {"extent": [0, 0, 9, 9], "fetch": {"url": "service"}}
        entry = {"layer": "survey", "field": "cover", "legend": {"match": "code", "classes": [["A", "pasture"]]}}
        cursors = []

        def page(url, params, check, transient):
            cursor = params["cql_filter"]
            cursors.append(cursor)
            self.assertEqual(params["bbox"], "0.0,0.0,4.0,4.0")
            self.assertEqual(transient, (404,))
            if len(cursors) == 2:
                raise OSError("transfer interrupted")
            body = document({"ogc_fid > -1": mark(2, "A") + mark(9, "unmapped"),
                             "ogc_fid > 9": mark(11, "A"), "ogc_fid > 11": ""}[cursor])
            check(body)
            return body

        with tempfile.TemporaryDirectory() as work, patch.object(asig.sources, "get", page), patch.object(asig.time, "sleep"):
            out = Path(work)
            args = source, entry, (-1, -1, 4, 4), out, 0.00001
            with self.assertRaises(OSError):
                asig.fetch(*args)
            asig.fetch(*args)
            kept = [f for path in sorted(out.glob("*.geojson")) for f in json.loads(path.read_bytes())["features"]]
            self.assertEqual([f["id"] for f in kept], [2, 11])
            self.assertEqual(cursors, ["ogc_fid > -1", "ogc_fid > 9", "ogc_fid > 9", "ogc_fid > 11"])
            self.assertEqual([len(p) for p in kept[0]["geometry"]["coordinates"]], [2, 1])

    def test_link_or_overlay_is_not_an_empty_polygon_window(self):
        for response in ("<NetworkLink/>", "<GroundOverlay/>", "<ServiceException/>"):
            with self.subTest(response=response), self.assertRaises(ValueError):
                asig.folder(document(response) if "Exception" not in response else response.encode(), "survey")
