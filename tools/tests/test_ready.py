"""Tests for `tools/ready.py`: a set of changed paths maps to a plan.

The gates themselves are never executed here, and nothing in this file needs `just` or Cargo.
"""

from __future__ import annotations

import io
import re
import sys
import unittest
from contextlib import redirect_stdout
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import ready
import test_plan


def package(name: str, root: str, product_root: str = ".") -> test_plan.Package:
    return test_plan.Package(
        name, root, f"{root}/Cargo.toml", product_root, frozenset(), ("main",), (), ()
    )


PACKAGES = {
    "obc-app": package("obc-app", "firmware/obc-app"),
    "obc-render": package("obc-render", "firmware/obc-render"),
    "obc-boot": package("obc-boot", "firmware/obc-boot", "firmware/obc-boot"),
    "obc-fw-nrf54l": package("obc-fw-nrf54l", "firmware/obc-fw-nrf54l", "firmware/obc-fw-nrf54l"),
}


EDGE = "changed Rust package obc-app: firmware/obc-app/src/app.rs"
FOUNDATION = f"{test_plan.FOUNDATION_CHANGED} Cargo.toml"


def unit(identifier: str, command: str = "", reason: str = EDGE) -> test_plan.Unit:
    return test_plan.Unit(id=identifier, jobs=["test"], command=command, reasons=[reason])


class ReadyPlanTests(unittest.TestCase):
    def plan(self, *changed: str, suites=()):
        selected = [value if isinstance(value, test_plan.Unit) else unit(value) for value in suites]
        return ready.plan(list(changed), packages=PACKAGES, selected=selected)

    def running(self, *changed: str, suites=()):
        return [gate.command for gate in self.plan(*changed, suites=suites) if gate.run]

    def skipped(self, *changed: str, suites=()):
        return {gate.command: gate.reason for gate in self.plan(*changed, suites=suites) if not gate.run}

    def test_documentation_change_plans_the_documentation_gates_only(self):
        changed = ("docs/content/riding.md",)
        self.assertEqual(
            self.running(*changed),
            ["just check-docs"],
        )
        skipped = self.skipped(*changed)
        self.assertEqual(skipped["cargo fmt --all"], "no Rust source changed")
        self.assertEqual(skipped["cargo clippy"], "no Cargo package changed")
        # A page inside a crate is not an input of the crate.
        self.assertEqual(self.skipped("firmware/obc-app/README.md")["cargo clippy"], "no Cargo package changed")

    def test_every_gate_prints_a_reason(self):
        for gate in self.plan("docs/content/riding.md"):
            self.assertTrue(gate.reason.strip(), gate.command)

    def test_single_crate_change_lints_and_tests_that_crate_only(self):
        running = self.running("firmware/obc-app/src/app.rs", suites={"rust.obc-app"})
        self.assertEqual(
            running,
            ["cargo fmt --all", "cargo clippy -p obc-app --all-targets -- -D warnings", "obc test -p obc-app"],
        )

    def test_a_standalone_cargo_root_formats_through_its_manifest_and_lints_from_inside(self):
        running = self.running("firmware/obc-boot/src/main.rs", suites={"rust.obc-boot"})
        self.assertIn("cargo fmt --manifest-path firmware/obc-boot/Cargo.toml", running)
        self.assertIn("bash tools/ci/obc-boot.sh clippy", running)
        self.assertNotIn("cargo fmt --all", running)
        # Its other sections build a release image: that is CI's work.
        self.assertFalse([command for command in running if command.startswith("obc test")])

    def test_a_board_change_lints_the_ci_form(self):
        running = self.running("firmware/obc-fw-nrf54l/src/lib.rs", suites={"rust.obc-fw-nrf54l"})
        self.assertIn("bash tools/ci/obc-fw-nrf54l.sh clippy", running)
        # The board crate pins thumbv8m and has no test harness, so neither form may appear.
        self.assertFalse([command for command in running if "--all-targets" in command])
        self.assertFalse([command for command in running if "--manifest-path" in command and "clippy" in command])

    def test_every_standalone_root_has_a_ci_script_with_a_clippy_section(self):
        scripts = test_plan.repository_root() / "tools" / "ci"
        for root in ready.STANDALONE_ROOTS:
            script = scripts / f"{Path(root).name}.sh"
            with self.subTest(root=root):
                self.assertRegex(script.read_text(), r"\nSECTIONS=\([^)]*\bclippy\b")

    def test_test_policy_and_test_sources_select_the_suites_check(self):
        for path in ("tools/testing/suites.toml", "tools/test_plan.py", "firmware/ui-frames.toml", "tools/tests/test_ready.py"):
            self.assertIn("obc suites check", self.running(path), path)
        self.assertNotIn("obc suites check", self.running("firmware/obc-app/src/app.rs"))

    def test_a_cargo_manifest_selects_the_licence_check(self):
        self.assertIn("tools/licenses/gen-third-party.sh --check", self.running("Cargo.lock"))
        self.assertIn(
            "tools/licenses/gen-third-party.sh --check",
            self.running("firmware/obc-app/Cargo.toml", suites={"rust.obc-app"}),
        )

    def test_ci_runs_the_selected_suites_that_build_and_a_gate_speaks_for_the_suite_it_does(self):
        # The suites that build nothing cost a fraction of a second, so they run here too.
        tools_tests = "mkdir -p .artifacts && rm -rf .artifacts/python && PYTHONPATH=. python3 -m unittest discover"
        selected = [
            unit("rust.obc-app", reason=FOUNDATION),
            unit("rust.obc-render", reason=FOUNDATION),
            unit("ci.rust-format", "obc check fmt", FOUNDATION),
            unit("ci.rust-clippy", "obc check clippy", FOUNDATION),
            unit("ci.dependency-direction", "python3 firmware/tools/check_dependencies.py", FOUNDATION),
            unit("python.repository-tools", tools_tests, FOUNDATION),
            unit("ci.wasm-size", "bash builder/build-wasm-bridges.sh", FOUNDATION),
            unit("web.planner-requests", "npm run test:planner --prefix builder/web/tests/browser", FOUNDATION),
            unit("ci.licenses", "tools/licenses/gen-third-party.sh --check", FOUNDATION),
            unit("ci.ui-snapshots", "obc shot --check", FOUNDATION),
            unit("ci.docs", "just check-docs", FOUNDATION),
            test_plan.Unit(
                id="ios.checks",
                jobs=["ios-unit"],
                command="python3 companion-ios/scripts/check.py",
                platforms=("windows",),
                reasons=[FOUNDATION],
            ),
        ]
        gates = self.plan("Cargo.toml", "firmware/obc-app/src/app.rs", suites=selected)
        lines = {gate.command: gate for gate in gates}

        # The tests of the changed package run, and those of a package that the change only reaches are CI's.
        self.assertEqual(
            [gate.command for gate in gates if gate.run],
            [
                "cargo fmt --all",
                "tools/licenses/gen-third-party.sh --check",
                "cargo clippy -p obc-app --all-targets -- -D warnings",
                "obc test -p obc-app",
                "python3 firmware/tools/check_dependencies.py",
                tools_tests,
            ],
        )
        # One line names every selected unit that CI runs: the suites that build, and the packages the change only reaches.
        self.assertEqual(
            lines["left to CI"].reason,
            "CI runs 5 selected unit(s): rust.obc-render, ci.wasm-size, web.planner-requests, ci.ui-snapshots, ci.docs",
        )
        self.assertNotIn("bash builder/build-wasm-bridges.sh", lines)
        self.assertEqual(
            lines["python3 companion-ios/scripts/check.py"].reason, "ios.checks runs only on windows"
        )
        # The format, the clippy and the licence gates do those suites' work here, so the suites have no second line.
        self.assertNotIn("obc check fmt", lines)
        self.assertNotIn("obc check clippy", lines)
        self.assertEqual(len([gate for gate in gates if gate.command.startswith("tools/licenses/")]), 1)
        # Nothing under docs/ changed, so the documentation gate does not speak for ci.docs, which CI runs.
        self.assertEqual(
            [gate.reason for gate in gates if gate.command == "just check-docs"],
            ["nothing under docs/ changed"],
        )
        # A selected Cargo package has no command of its own.
        self.assertNotIn("", lines)
        for gate in gates:
            self.assertTrue(gate.reason.strip(), gate.command)

        gates = self.plan("Cargo.toml", "docs/content/riding.md", suites=selected)
        self.assertEqual([gate.run for gate in gates if gate.command == "just check-docs"], [True])
        self.assertNotIn("ci.docs", {gate.command: gate for gate in gates}["left to CI"].reason)

    def test_the_free_command_rule_reads_every_executable_a_command_names(self):
        # Each row is a form a suite command can take. A separator the lexer does not cut out
        # of its neighbour would hide the executable behind it, which is how a build slips in.
        for command, free in (
            ("python3 tools/check_card_scheduler.py", True),
            ("mkdir -p .artifacts && rm -rf .artifacts/x && python3 -m unittest discover", True),
            ("PYTHONPATH=. python3 -m pytest builder/tests/", True),
            ("uv run --locked --group dev --group planner-snow python -m xmlrunner discover", True),
            ("PYTHONPATH=. uv run --locked --group builder-test python -m pytest builder/tests/", True),
            ("uv run --locked --group dev cargo build", False),
            ("uv build", False),
            ("python3 a.py; cargo build --release", False),
            ("python3 a.py&&cargo build --release", False),
            ("python3 a.py | cargo build --release", False),
            ("python3 a.py & cargo build --release", False),
            ("python3 a.py\ncargo build --release", False),
            ("cd builder/web && npm test", False),
            ("xvfb-run -a dbus-run-session -- python3 a.py", False),
        ):
            self.assertEqual(ready.builds_nothing(command), free, command)

    def test_only_the_format_gate_writes(self):
        writing = [gate.command for gate in self.plan("firmware/obc-app/src/app.rs") if gate.writes]
        self.assertEqual(writing, ["cargo fmt --all"])

    def test_a_rewritten_file_is_reported_instead_of_the_skeleton(self):
        # Two status readings: the tree before the format gate, and the tree it left behind.
        readings = iter(({"src/b.rs": " M"}, {"src/a.rs": " M", "src/b.rs": " M"}))
        gates = [ready.Gate("true", "demo", True, writes=True), ready.Gate("true", "demo", True)]

        with redirect_stdout(io.StringIO()):
            code, formatted = ready.run_gates(gates, Path("."), status=lambda _root: next(readings))

        self.assertEqual((code, formatted), (0, ["src/a.rs"]))

    def test_an_unchanged_tree_reports_nothing(self):
        gates = [ready.Gate("true", "demo", True, writes=True)]
        with redirect_stdout(io.StringIO()):
            code, formatted = ready.run_gates(gates, Path("."), status=lambda _root: {"src/b.rs": " M"})
        self.assertEqual((code, formatted), (0, []))

    def test_surfaces_name_the_changed_areas(self):
        self.assertEqual(
            ready.surfaces(["firmware/obc-app/src/app.rs", "docs/content/riding.md", "Cargo.lock"]),
            ["(repository root)", "docs", "firmware"],
        )


if __name__ == "__main__":
    unittest.main()
