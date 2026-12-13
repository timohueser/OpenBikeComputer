import json
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from tools import step_pool, step_request


class StepRequestTests(unittest.TestCase):
    def test_a_view_links_each_file_by_its_path(self):
        with tempfile.TemporaryDirectory() as temp:
            object_ = Path(temp, "object")
            object_.write_text("tile")
            view = step_request.view({"tiles/a.pbf": str(object_)}, Path(temp, "view"))
            self.assertEqual(Path(view, "tiles/a.pbf").read_text(), "tile")
            self.assertTrue(Path(view, "tiles/a.pbf").is_symlink())
            with self.assertRaisesRegex(ValueError, "not a relative path"):
                step_request.view({"../a.pbf": str(object_)}, Path(temp, "other"))

    def test_the_metrics_name_the_workers_of_the_largest_pool_of_the_step(self):
        with tempfile.TemporaryDirectory() as temp, mock.patch.object(step_pool, "largest", 0):
            request = {"metrics": str(Path(temp, "metrics.json"))}
            step_request.metrics(request, {"tiles": 7})
            self.assertEqual(json.loads(Path(request["metrics"]).read_text()), {"tiles": 7})
            for workers in (3, 2):
                with step_pool.pool(workers):
                    pass
            step_request.metrics(request, {"tiles": 7})
            self.assertEqual(json.loads(Path(request["metrics"]).read_text()), {"tiles": 7, "workers": 3})


if __name__ == "__main__":
    unittest.main()
