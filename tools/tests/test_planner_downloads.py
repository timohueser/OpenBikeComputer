"""Area selections reuse published bytes, preserve coverage, and support resume."""

import gzip
import hashlib
import json
import os
from pathlib import Path
import tempfile
import threading
import unittest
from unittest.mock import patch
from urllib.error import HTTPError
from urllib.request import Request, urlopen

from tools import planner_downloads as downloads, planner_runtime as runtime, planner_offline as offline


class PlannerDownloads(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        self.source = self.root / "source"
        self.source.mkdir()
        files = {}
        packs = {"left": "maps/tiles/basemap/9-267-177.pmtiles", "right": "maps/tiles/basemap/9-268-177.pmtiles"}
        for name, data in {"routing/directory.bin": b"abcdef", "routing/package.json": b"package", "search/left.sqlite": b"left places",
                           "search/right.sqlite": b"right places", packs["left"]: b"left tiles", packs["right"]: b"right tiles",
                           "maps/tiles/places/0-0-0.pmtiles": b"places", "maps/tiles/overlays/6-33-22.pmtiles": b"networks", "offline/fonts/Sans.pbf": b"glyphs"}.items():
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
            files[name] = offline.pack_file(path, self.source / "objects")
        manifest = {"format": 1, "bounds": [7.8, 48, 9, 48.4], "region": "test", "profiles": ["road"]}
        (self.source / "cells").mkdir()
        for side, cell, box in [("left", "9-267-177", [7.8, 48, 8.4375, 48.4]), ("right", "9-268-177", [8.4375, 48, 9, 48.4])]:
            pick = lambda *names: {name: files[name] for name in names}
            (self.source / "cells" / f"{cell}.json").write_bytes(runtime.encoded({"format": 5, "id": cell,
                "bounds": box, "files": pick(f"search/{side}.sqlite"),
                "packs": pick(packs[side], "maps/tiles/places/0-0-0.pmtiles", "maps/tiles/overlays/6-33-22.pmtiles")}))
        shared = {f"maps/assets/fonts/Sans/{name}.pbf": "offline/fonts/Sans.pbf" for name in ("0-255", "256-511")}
        shared.update({name: name for name in ("routing/directory.bin", "routing/package.json")})
        publication = {"format": 5, "zoom": 9, "release": manifest, "cells": ["9-267-177", "9-268-177"],
            "shared": shared, "assets": {name: files[name] for name in set(shared.values())}}
        (self.source / "catalog.json").write_bytes(runtime.encoded(publication))
        self.left, self.packs = [7.9, 48.1, 8.3, 48.3], packs
        self.public = "https://releases.test/planner-api/services/" + "f" * 64 + "/downloads"
        self.pool = "https://pool.test/planner/objects"
        self.service = downloads.Downloads(self.source, self.root / "cache", 1000000, self.pool, self.public)

    def test_only_an_ip_address_serves_over_http(self):
        for host in ("192.168.1.5", "127.0.0.1", "100.64.1.2", "203.0.113.5", "[::1]"):
            downloads.Downloads(self.source, self.root / "cache", 1000000, self.pool, f"http://{host}:8710/downloads")
        with self.assertRaisesRegex(ValueError, "HTTP at an IP address"):
            downloads.Downloads(self.source, self.root / "cache", 1000000, self.pool, "http://releases.test/downloads")

    def request(self, bounds=None):
        return {"bounds": bounds or [7.8, 48, 9, 48.4]}

    def test_selection_reuses_static_objects_and_rounds_outward(self):
        before = {p.name: p.read_bytes() for p in (self.source / "objects").iterdir()}
        request = self.request(self.left)
        first = self.service.prepare(request)
        self.assertEqual(first["state"], "ready")
        self.assertEqual(first["source"], self.public + "/bundles/" + first["id"])
        self.assertEqual(first, self.service.prepare(request))
        directory = self.service.cache / first["id"]
        manifest = json.loads((directory / "release.json").read_bytes())
        bundle = json.loads((directory / "bundle.json").read_bytes())
        self.assertEqual((manifest["bounds"], manifest["terrain_bounds"]), ([7.8, 48, 8.4375, 48.4],) * 2)
        self.assertEqual({key: manifest["offline"][key] for key in ("format", "zoom")}, {"format": 4, "zoom": 9})
        self.assertNotIn("map_zoom", manifest["offline"])
        self.assertEqual(manifest["offline"]["cells"], [{"id": "9-267-177", "bounds": [7.8, 48, 8.4375, 48.4], "files": ["search/left.sqlite"]}])
        self.assertIn("search/left.sqlite", bundle["files"])
        self.assertIn("maps/tiles/places/0-0-0.pmtiles", bundle["files"])
        self.assertIn("maps/places.json", bundle["files"])
        self.assertNotIn("search/right.sqlite", bundle["files"])
        fonts = [bundle["files"][f"maps/assets/fonts/Sans/{name}.pbf"] for name in ("0-255", "256-511")]
        self.assertEqual(fonts, [self.service.publication["assets"]["offline/fonts/Sans.pbf"]] * 2)
        self.assertEqual(manifest["files"]["maps/assets/fonts/Sans/0-255.pbf"]["bytes"], len(b"glyphs"))
        self.assertIn("maps/tiles/overlays/6-33-22.pmtiles", bundle["files"])
        overlays = bundle["files"]["maps/overlays.json"]["transport"]["sha256"]
        tilejson = json.loads(gzip.decompress((directory / "objects" / overlays).read_bytes()))
        self.assertEqual((tilejson["tiles"], tilejson["minzoom"]),
                         ([f"https://offline.openbikecomputer.invalid/{first['id']}/overlays/{{z}}/{{x}}/{{y}}"], 6))
        # The pool has each published object: the service keeps and marks only the files that it writes.
        self.assertEqual((bundle["format"], bundle["objects_url"]), (2, self.pool))
        self.assertIs(bundle["files"]["maps/overlays.json"]["transport"]["service"], True)
        static = bundle["files"]["routing/directory.bin"]["transport"]
        self.assertNotIn("service", static)
        self.assertFalse((directory / "objects" / static["sha256"]).exists())
        self.assertEqual(before, {p.name: p.read_bytes() for p in (self.source / "objects").iterdir()})
        restarted = downloads.Downloads(self.source, self.service.cache, 1000000, self.pool, self.public)
        self.assertEqual(first, restarted.prepare(request))

    def test_a_selection_takes_the_packs_of_each_of_its_cells_and_reads_only_their_files(self):
        packs = lambda job: {name for name in json.loads((self.service.cache / job["id"] / "bundle.json").read_bytes())["files"]
                             if name.startswith("maps/tiles/")}
        shared = {"maps/tiles/places/0-0-0.pmtiles", "maps/tiles/overlays/6-33-22.pmtiles"}
        self.assertEqual(packs(self.service.prepare(self.request())), {*self.packs.values(), *shared})
        right = self.source / "cells/9-268-177.json"
        body = right.read_bytes()
        right.unlink()
        self.assertEqual(packs(self.service.prepare(self.request(self.left))), {self.packs["left"], *shared})
        with self.assertRaisesRegex(ValueError, "no file of cell 9-268-177"):
            self.service.prepare(self.request([8.5, 48.1, 8.9, 48.3]))
        right.write_bytes(body)
        before = self.service.prepare(self.request([8.5, 48.1, 8.9, 48.3]))
        right.write_bytes(body + b" ")
        restarted = downloads.Downloads(self.source, self.service.cache, 1000000, self.pool, self.public)
        self.assertNotEqual(before, restarted.prepare(self.request([8.5, 48.1, 8.9, 48.3])), "the id covers the cell file")

    def test_an_oversized_job_reads_no_file_and_an_equal_job_reads_no_cell_file_again(self):
        first = self.service.prepare(self.request())
        fresh = downloads.Downloads(self.source, self.service.cache, 1000000, self.pool, self.public)
        reads, original = [], Path.read_bytes
        def read(path):
            reads.append(path.name)
            return original(path)
        with patch.object(Path, "read_bytes", read):
            with patch.object(downloads, "MAX_CELLS", 1), self.assertRaisesRegex(ValueError, "too large"):
                fresh.prepare(self.request())
            self.assertEqual(first, self.service.prepare(self.request()))
        self.assertEqual(reads, [])
        with patch.object(downloads, "MAX_CELLS", 1):
            self.service.prepare(self.request([7.8, 48, 8.4375, 48.4]))  # The east edge is the next cell's west edge.

    def test_new_selection_has_no_reservation_and_is_immediate(self):
        request = self.request()
        first = self.service.prepare(request)
        second = self.service.prepare(self.request(self.left))
        self.assertEqual(first["state"], "ready")
        self.assertEqual(second["state"], "ready")
        self.assertNotEqual(first["id"], second["id"])
        self.assertIsNotNone(self.service.selection(first["id"]))

    def test_invalid_coverage_and_disk_capacity_do_not_leave_selections(self):
        for value in ([0, 0, 1, 1], [7, 47, 7, 48], [7, 47, float("nan"), 48], [True, 47, 8, 48]):
            with self.subTest(bounds=value), self.assertRaises(ValueError):
                self.service.prepare(self.request(value))
        self.service.max_cache_bytes = 1
        with self.assertRaisesRegex(ValueError, "no space"):
            self.service.prepare(self.request())
        self.assertFalse(list(self.service.cache.iterdir()))

    def test_failed_metadata_write_cleans_staging_and_allows_retry(self):
        original = Path.write_bytes
        def write(path, data):
            if path.name == "bundle.json": raise OSError("disk write failed")
            return original(path, data)
        with patch.object(Path, "write_bytes", write), self.assertRaises(OSError):
            self.service.prepare(self.request())
        self.assertFalse(list(self.service.cache.iterdir()))
        self.assertEqual(self.service.prepare(self.request())["state"], "ready")

    def test_publication_identity_covers_packing_changes_and_checks_cell_metadata(self):
        first = self.service.prepare(self.request())
        path = self.source / "catalog.json"
        publication = json.loads(path.read_bytes())
        publication["zoom"] = 10
        path.write_bytes(runtime.encoded(publication))
        newer = downloads.Downloads(self.source, self.service.cache, 1000000, self.pool, self.public)
        self.assertNotEqual(first["id"], newer.prepare(self.request())["id"])

    def test_a_selection_carries_the_routing_directory_and_no_routing_pack(self):
        job = self.service.prepare(self.request(self.left))
        directory = self.service.cache / job["id"]
        manifest = json.loads((directory / "release.json").read_bytes())
        bundle = json.loads((directory / "bundle.json").read_bytes())
        assets = self.service.publication["assets"]
        for name in ("routing/directory.bin", "routing/package.json"):
            self.assertEqual(bundle["files"][name], assets[name])
        self.assertEqual(manifest["routing_package"], hashlib.sha256(b"abcdef").hexdigest())
        self.assertEqual(manifest["region"], "area-" + job["id"][:24])
        self.assertNotIn("source_routing", manifest["offline"])
        self.assertFalse([name for name in bundle["files"] if name == "routing/blocks.json" or name.startswith("routing/packs/")])

    def test_a_pool_change_keeps_the_old_quote_and_uses_a_new_cache_entry(self):
        old = self.service.prepare(self.request())
        old_directory = self.service.cache / old["id"]
        before = {path.name: path.read_bytes() for path in old_directory.iterdir() if path.is_file()}
        newer = downloads.Downloads(self.source, self.service.cache, 1000000,
                                    "https://new-pool.test/planner/objects", self.public)
        current = newer.prepare(self.request())
        self.assertNotEqual(old["id"], current["id"])
        self.assertEqual(before, {path.name: path.read_bytes() for path in old_directory.iterdir() if path.is_file()})
        self.assertIsNotNone(self.service.selection(old["id"]))
        bundle = json.loads((newer.cache / current["id"] / "bundle.json").read_bytes())
        self.assertEqual(bundle["objects_url"], newer.objects_url)

    def test_metadata_cache_evicts_the_oldest_selection(self):
        first = self.service.prepare(self.request(self.left))
        directory = self.service.cache / first["id"]
        second = self.service.prepare(self.request([8.5, 48.1, 8.9, 48.3]))
        third = self.service.prepare(self.request())
        size = lambda identity: sum(p.stat().st_size for p in (self.service.cache / identity).rglob("*") if p.is_file())
        self.service.max_cache_bytes = size(second["id"]) + size(third["id"])
        import shutil
        shutil.rmtree(self.service.cache / third["id"])
        os.utime(directory, (1, 1))
        self.assertEqual(third, self.service.prepare(self.request()))
        self.assertIsNone(self.service.selection(first["id"]))
        self.assertIsNotNone(self.service.selection(second["id"]))

    def serve(self):
        server = downloads.ThreadingHTTPServer(("127.0.0.1", 0), downloads.handler(self.service))
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        def close():
            server.shutdown(); server.server_close(); thread.join()
        self.addCleanup(close)
        return f"http://127.0.0.1:{server.server_port}"

    def test_generated_metadata_travels_gzip_and_decodes_to_the_release_file(self):
        job = self.service.prepare(self.request())
        base = f"{self.serve()}/bundles/{job['id']}"
        with urlopen(f"{base}/bundle.json") as response:
            entry = json.load(response)["files"]["maps/basemap.json"]
        self.assertEqual(entry["transport"]["encoding"], "gzip")
        with urlopen(f"{base}/objects/{entry['transport']['sha256']}") as response:
            data = gzip.decompress(response.read())
        self.assertEqual((len(data), hashlib.sha256(data).hexdigest()), (entry["bytes"], entry["sha256"]))
        self.assertEqual(json.loads(data)["bounds"], [7.8, 48, 9, 48.4])

    def test_http_supports_exact_ranges_and_serves_no_pool_object_or_traversal(self):
        base = self.serve()
        with urlopen(Request(base + '/jobs', data=runtime.encoded(self.request()), headers={"Content-Type": "application/json"})) as response:
            job = json.load(response)
        self.assertEqual(job["source"], self.public + "/bundles/" + job["id"])
        with urlopen(base + '/catalog') as response:
            catalog = json.load(response)
            self.assertEqual((catalog['format'], catalog['sha256']), (2, runtime.digest(self.source / 'catalog.json')))
        bundle = json.loads((self.service.cache / job["id"] / "bundle.json").read_bytes())
        digest = bundle["files"]["maps/basemap.json"]["transport"]["sha256"]
        wire = (self.service.cache / job["id"] / "objects" / digest).read_bytes()
        url = f"{base}/bundles/{job['id']}/objects/{digest}"
        # A selection being built holds the cache lock; object reads never wait for it.
        with self.service.lock, urlopen(Request(url, headers={"Range": "bytes=2-4"}), timeout=5) as response:
            self.assertEqual(response.status, 206)
            self.assertEqual(response.headers["Content-Range"], f"bytes 2-4/{len(wire)}")
            self.assertEqual(response.read(), wire[2:5])
        with urlopen(Request(url, method="HEAD")) as response:
            self.assertEqual(response.headers["Content-Length"], str(len(wire)))
            self.assertEqual(response.read(), b"")
        with self.assertRaises(HTTPError) as failure:
            urlopen(Request(url, headers={"Range": f"bytes={len(wire)}-"}))
        self.assertEqual(failure.exception.code, 416)
        published = bundle["files"]["routing/directory.bin"]["transport"]["sha256"]
        for path in (f"objects/{published}", "%2e%2e/release.json"):
            with self.subTest(path=path), self.assertRaises(HTTPError) as failure:
                urlopen(f"{base}/bundles/{job['id']}/{path}")
            self.assertEqual(failure.exception.code, 404)
