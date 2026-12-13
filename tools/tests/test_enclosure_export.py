"""The simulation reads the enclosure export through its manifest: the two must agree."""

import json
from pathlib import Path
import unittest

EXPORT = Path(__file__).resolve().parents[2] / "hardware" / "enclosure" / "export"
CLASSES = {"plastic", "metal", "glass", "board", "battery", "display", "cable", "other"}


class EnclosureExportTests(unittest.TestCase):
    def test_manifest_names_every_file_and_every_solid(self):
        bodies = json.loads((EXPORT / "manifest.json").read_text())["bodies"]
        on_disk = {f"bodies/{path.name}" for path in (EXPORT / "bodies").iterdir()}
        self.assertEqual({body["file"] for body in bodies}, on_disk)
        step = (EXPORT / "assembly.step").read_text()
        for body in bodies:
            with self.subTest(body=body["name"]):
                self.assertIn(body["class"], CLASSES)
                self.assertIn(f"'{body['name']}'", step)
                # A binary STL is an 84-byte head and 50 bytes for each triangle.
                self.assertEqual((EXPORT / body["file"]).stat().st_size, 84 + 50 * body["stl_triangles"])


if __name__ == "__main__":
    unittest.main()
