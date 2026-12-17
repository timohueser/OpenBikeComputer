"""The tool preparation and offline source boundary of the basemap step."""

import io
import os
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest.mock import patch

from tools import basemap_tool as tool, planner_basemap as basemap


ROADS = "basemaps-pinned/tiles/src/main/java/com/protomaps/basemap/layers/Roads.java"


def source(archive, roads):
    with tarfile.open(archive, "w:gz") as bundle:
        pom = b"<project><properties><planetiler.version>0.10.2</planetiler.version></properties></project>"
        for name, data in (("basemaps-pinned/tiles/pom.xml", pom), (ROADS, roads.encode())):
            info = tarfile.TarInfo(name)
            info.size = len(data)
            bundle.addfile(info, io.BytesIO(data))


class BasemapTest(unittest.TestCase):
    def test_preparation_packages_the_pinned_planetiler_and_keeps_only_the_jar(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            archive, jar = root / "source.tar.gz", root / "basemap.jar"
            source(archive, "    rule(\n" + tool.LIFTS[0] + "\n    ),\n")

            def package(argv, *, cwd, check):
                self.assertTrue(check)
                if argv == ["mvn", "-B", "-q", "dependency:go-offline"]:
                    # The upstream rule keeps the lifts that riders take.
                    self.assertIn(tool.LIFTS[1], (cwd.parent / ROADS.removeprefix("basemaps-pinned/")).read_text())
                    return
                # Every download happens before `package`, which runs offline.
                self.assertEqual(argv[:5], ["mvn", "-B", "-q", "-o", "package"])
                self.assertIn("-DskipTests", argv)
                (cwd / "target").mkdir()
                (cwd / "target/protomaps-basemap-HEAD-with-deps.jar").write_bytes(b"prepared jar")

            with patch.object(tool.subprocess, "run", side_effect=package) as run:
                tool.prepare(archive, jar)
            self.assertEqual(run.call_count, 2)
            self.assertEqual(jar.read_bytes(), b"prepared jar")
            self.assertEqual(set(root.iterdir()), {archive, jar})
            for version in ("0.10.2-SNAPSHOT", "LATEST", "[0.10.2,0.11.0)"):
                with self.subTest(version=version):
                    with tarfile.open(archive, "w:gz") as bundle:
                        pom = f"<project><properties><planetiler.version>{version}</planetiler.version></properties></project>".encode()
                        info = tarfile.TarInfo("basemaps-pinned/tiles/pom.xml")
                        info.size = len(pom)
                        bundle.addfile(info, io.BytesIO(pom))
                    with patch.object(tool.subprocess, "run") as run:
                        with self.assertRaisesRegex(ValueError, "pin a Planetiler release"):
                            tool.prepare(archive, jar)
                        run.assert_not_called()

    def test_an_upstream_change_of_the_cable_car_rule_stops_the_preparation(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            archive = root / "source.tar.gz"
            source(archive, 'rule(with("aerialway", "cable_car", "gondola"))')
            with patch.object(tool.subprocess, "run") as run:
                with self.assertRaisesRegex(ValueError, "no longer has the cable car rule"):
                    tool.prepare(archive, root / "basemap.jar")
                run.assert_not_called()

    def test_the_bake_has_every_store_input_and_disables_downloads(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            output = root / "output"
            output.mkdir()
            snapshots = {}
            for source, name in basemap.SOURCES.items():
                path = root / source
                path.write_bytes(b"input")
                snapshots[source] = {name: str(path)}
            jar, osm = root / "jar", root / "osm"
            jar.write_bytes(b"jar")
            osm.write_bytes(b"osm")
            snapshots["protomaps-basemaps"] = {"basemap.jar": str(jar)}
            request = {"output": str(output), "snapshots": snapshots,
                       "layers": {"planner/osm/bounds": {"osm.pbf": str(osm)}},
                       "options": {"areas": [[7, 47, 7.5, 47.25], [-105.3, 39.9, -105.2, 40.0]],
                                   "attribution": "credits"}}

            def bake(argv, *, cwd, check):
                self.assertIn("-Xmx4096m", argv, "at least 4 GiB")
                self.assertIn("--storage=mmap", argv)
                self.assertIn("--download=false", argv)
                self.assertNotIn("--download", argv)
                self.assertIn(f"--osm-path={osm}", argv)
                # Planetiler ignores the polygon beside --bounds.
                self.assertFalse(any(arg.startswith("--bounds") for arg in argv))
                self.assertIn(f"--polygon={cwd / 'reach.poly'}", argv)
                self.assertEqual((cwd / "reach.poly").read_text(),
                                 "reach\n"
                                 "1\n 7 47\n 7.5 47\n 7.5 47.25\n 7 47.25\n 7 47\nEND\n"
                                 "2\n -105.3 39.9\n -105.2 39.9\n -105.2 40.0\n -105.3 40.0\n -105.3 39.9\nEND\n"
                                 "END\n")
                self.assertIn("--attribution=credits", argv)
                self.assertTrue(check)
                for source, name in basemap.SOURCES.items():
                    self.assertEqual((cwd / "data/sources" / name).resolve(), (root / source).resolve())
                (output / "basemap.pmtiles").write_bytes(b"PMTiles")

            with patch.object(basemap.subprocess, "run", side_effect=bake), \
                    patch.dict(basemap.os.environ, {"OBC_DATA_MEMORY_BYTES": str(10 << 30)}):
                basemap.step(request)
            self.assertEqual((output / "basemap.pmtiles").read_bytes(), b"PMTiles")
            os.truncate(osm, 12 << 30)
            with patch.dict(basemap.os.environ, {"OBC_DATA_MEMORY_BYTES": str(10 << 30)}):
                self.assertEqual(basemap.heap_mib(osm), 6144, "half of the extract")
            with patch.dict(basemap.os.environ, {"OBC_DATA_MEMORY_BYTES": str(5 << 30)}):
                self.assertEqual(basemap.heap_mib(osm), 5120, "no more than the memory that the step gets")
            with patch.dict(basemap.os.environ, {"OBC_DATA_MEMORY_BYTES": str(1 << 30)}):
                self.assertEqual(basemap.heap_mib(osm), 4096, "at least 4 GiB, even past that memory")
            for source in basemap.SOURCES:
                with self.subTest(source=source):
                    path = root / source
                    path.unlink()
                    with patch.object(basemap.subprocess, "run") as run:
                        with self.assertRaisesRegex(ValueError, "missing input file"):
                            basemap.step(request)
                        run.assert_not_called()
                    path.write_bytes(b"input")


if __name__ == "__main__":
    unittest.main()
