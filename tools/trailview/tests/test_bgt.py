"""PDOK paginates a dated BGT survey, including later-retired features."""

import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tools.trailview import bgt


class BgtTest(unittest.TestCase):
    def test_paged_survey_replaces_partial_capture(self):
        instant = "2026-12-01T00:00:00Z"
        endpoint = "https://example.test/items"
        entry = {"field": "cover", "datetime": instant, "legend": {"classes": [["heide", "heath"]]}}
        geometry = {"type": "Polygon", "coordinates": [[[0, 0], [1, 0], [1, 1], [0, 0]]]}

        def feature(key, **overrides):
            properties = {"lokaal_id": key, "status": "bestaand", "plus_status": None, "cover": "heide",
                          "eind_registratie": None, "tijdstip_registratie": "2020-01-01T00:00:00Z",
                          "termination_date": None, **overrides}
            return {"geometry": geometry, "properties": properties}

        def page(features, links):
            return json.dumps({"numberReturned": len(features), "numberMatched": 5, "features": features, "links": links})

        first = page([feature("a"), feature("plan", plus_status="plan")],
                     [{"rel": "next", "href": f"{endpoint}?cursor=2&datetime={instant}"}])
        last = page([feature("a"), feature("ended", eind_registratie=instant),
                     feature("b", eind_registratie="2026-12-02T00:00:00Z")], [])
        with tempfile.TemporaryDirectory() as tmp, patch.object(bgt, "get", side_effect=[first, last]):
            out = Path(tmp)
            (out / "features-00002.geojson").touch()
            bgt.fetch_bgt(endpoint, entry, [0, 0, 1, 1], out)
            ids = [f["id"] for p in sorted(out.iterdir()) for f in json.loads(p.read_bytes())["features"]]
            self.assertEqual(ids, ["a", "b"])
