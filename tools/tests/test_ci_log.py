"""Tests for `tools/ci_log.py`: a raw job log reduces to the lines before its error markers."""

from __future__ import annotations

import json
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import ci_log

STAMP = "2026-01-01T00:00:00.0000000Z "
LOG = "".join(
    STAMP + line + "\n"
    for line in (
        "##[group]Run bash tools/ci/test.sh nextest-fast",
        "   Compiling obc-app v0.1.0",
        "\x1b[32;1m        PASS\x1b[0m [   0.011s] obc-app a::passes",
        "        FAIL [   0.011s] obc-app a::fails",
        "thread 'a::fails' panicked at src/a.rs:3:5:",
        "assertion failed: false",
        "     Summary [   0.5s] 2 tests run: 1 passed, 1 failed",
        "##[error]Process completed with exit code 100.",
        "##[group]Run python3 -m xmlrunner",
        "##[error]Process completed with exit code 1.",
    )
)


class ExcerptTests(unittest.TestCase):
    def test_timestamps_colour_and_progress_lines_are_gone(self):
        (window,) = ci_log.excerpts(LOG, lines=100)
        self.assertEqual(window[0], "##[group]Run bash tools/ci/test.sh nextest-fast")
        self.assertNotIn("   Compiling obc-app v0.1.0", window)
        self.assertFalse(any("PASS" in line for line in window))
        self.assertIn("assertion failed: false", window)

    def test_the_window_is_the_lines_before_the_marker_and_adjacent_windows_merge(self):
        (window,) = ci_log.excerpts(LOG, lines=2)
        self.assertEqual(
            window,
            [
                "assertion failed: false",
                "     Summary [   0.5s] 2 tests run: 1 passed, 1 failed",
                "##[error]Process completed with exit code 100.",
                "##[group]Run python3 -m xmlrunner",
                "##[error]Process completed with exit code 1.",
            ],
        )


def job(name, conclusion, runner="", steps=()):
    return {"id": name, "name": name, "conclusion": conclusion, "runner_name": runner, "steps": list(steps)}


class NoRunnerTests(unittest.TestCase):
    NOTES = {
        "ios-app": "The job was not acquired by Runner of type hosted even after multiple attempts",
        "ios-unit": "Canceling since a higher priority waiting request for ci-CI-refs/heads/develop exists",
    }

    def lost(self, jobs):
        def gh(_, path):
            return json.dumps([{"message": self.NOTES[path.split("/")[-2]]}])

        with patch.object(ci_log, "gh", gh):
            return ci_log.no_runner(jobs)

    def test_only_the_annotation_makes_a_cancelled_job_a_missing_runner(self):
        jobs = [job("ios-app", "cancelled"), job("ios-unit", "cancelled"), job("test", "cancelled", "runner 1")]
        self.assertEqual(self.lost(jobs), ["ios-app"])

    def test_the_gate_decides_whether_a_missing_runner_is_accepted(self):
        run = {"databaseId": 1, "status": "completed", "conclusion": "failure", "url": "", "displayTitle": ""}
        for gate, status in (("success", 0), ("failure", 1)):
            jobs = [job("ios-app", "cancelled"), job("ci", gate, "runner 1")]
            with patch.object(ci_log, "run_by_id", return_value=run), patch.object(
                ci_log, "run_jobs", return_value=jobs
            ), patch.object(ci_log, "no_runner", return_value=["ios-app"]), patch.object(
                ci_log, "job_log", return_value=""
            ), patch("builtins.print") as out:
                self.assertEqual(ci_log.main(["1"]), status)
            self.assertEqual(any("accepts" in call.args[0] for call in out.call_args_list), gate == "success")


if __name__ == "__main__":
    unittest.main()
