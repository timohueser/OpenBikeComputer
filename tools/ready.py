#!/usr/bin/env python3
"""`obc ready` — the local gates of a change, before a push.

The rule table below maps the changed paths to gates, and every gate prints `run` or `skip` with one
reason: the format, the lint and the tests of each changed package, and the cheap checks of the
changed documentation, manifests and test policy.

Of the units that the change selects, a gate here does the work of some, and a suite that builds
nothing runs here too. One line names the other selected units, which CI runs: the suites that
build, and the Cargo packages that the change only reaches.

The format gate writes. When it rewrites a file, the tree is no longer the tree that was about to be
pushed, so the command names the files and stops.

The gates run in the order below: the static checks first, the compiling gates last.
"""

from __future__ import annotations

import argparse
import shlex
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import Iterable, Mapping, Sequence

sys.path.insert(0, str(Path(__file__).resolve().parent))

import test_plan

#: Cargo roots beside the root workspace. Each one formats through its own manifest.
STANDALONE_ROOTS = tuple(root for root in test_plan.PRODUCT_ROOTS if root != test_plan.ROOT_WORKSPACE)

#: Paths that make `obc suites check` necessary, beside the test policy `test_plan` already names.
TEST_SOURCE_PATTERNS = (
    "**/tests/**",
    "**/test_*.py",
    "**/*_test.py",
    "**/*Tests.swift",
    "**/*.test.ts",
    "firmware/ui-frames.toml",
    "firmware/ui-snapshots.sha256",
)

#: The documentation surface each documentation gate reads.
DOCS = "docs/"

#: This known delegate renders with stdlib Python and does not build a product.
DOCS_CHECK = "just check-docs"

#: Executables that run a check instead of a build. A script can still start a compiler probe,
#: but it does not build the repository, so it belongs in a pre-flight. Any other executable may
#: drive a build behind a wrapper, so a command this table does not name is CI's work.
FREE_EXECUTABLES = {"cd", "mkdir", "python", "python3", "rm"}

#: The words that separate one command from the next inside a suite command.
SEPARATORS = {"&", "&&", "||", ";", "|"}


@dataclass(frozen=True)
class Gate:
    """One command, and why the change does or does not select it."""

    command: str
    reason: str
    run: bool
    #: The declared suite whose command does this same work, if there is one.
    covered_by: str = ""
    #: The gate rewrites files, so the tree is compared before and after it.
    writes: bool = False


def cargo_root(path: str) -> str:
    """The Cargo root that owns a path."""

    for root in STANDALONE_ROOTS:
        if path.startswith(f"{root}/"):
            return root
    return test_plan.ROOT_WORKSPACE


def owns(package: test_plan.Package, path: str) -> bool:
    """Whether a Cargo package contains a path, by the same rule the test plan uses."""

    if Path(path).name in test_plan.PAGE_NAMES:
        return False
    prefix = "" if package.root == test_plan.ROOT_WORKSPACE else f"{package.root}/"
    return path == package.manifest or (bool(prefix) and path.startswith(prefix))


def _format_gates(changed: Sequence[str]) -> list[Gate]:
    rust = sorted(path for path in changed if path.endswith(".rs"))
    if not rust:
        return [Gate("cargo fmt --all", "no Rust source changed", False)]
    gates = []
    for root in sorted({cargo_root(path) for path in rust}):
        first = next(path for path in rust if cargo_root(path) == root)
        command = (
            "cargo fmt --all"
            if root == test_plan.ROOT_WORKSPACE
            else f"cargo fmt --manifest-path {root}/Cargo.toml"
        )
        gates.append(Gate(command, f"Rust changed in {root}: {first}", True, covered_by="ci.rust-format", writes=True))
    return gates


def _package_gates(changed: Sequence[str], packages: Mapping[str, test_plan.Package]) -> list[Gate]:
    """The lint of each changed package, and the tests of each changed package of the root workspace.

    A standalone root lints through the `clippy` section of its CI script. Its other sections build
    a release image, which is CI's work.
    """

    lints, tests = [], []
    for name, package in sorted(packages.items()):
        hit = next((path for path in sorted(changed) if owns(package, path)), "")
        if not hit:
            continue
        reason = f"package {name} changed: {hit}"
        if package.product_root == test_plan.ROOT_WORKSPACE:
            lints.append(Gate(f"cargo clippy -p {name} --all-targets -- -D warnings", reason, True, covered_by="ci.rust-clippy"))
            tests.append(Gate(f"obc test -p {name}", reason, True, covered_by=f"rust.{name}"))
        else:
            lints.append(Gate(f"bash tools/ci/{Path(package.product_root).name}.sh clippy", reason, True, covered_by="ci.rust-clippy"))
    if not lints:
        return [Gate("cargo clippy", "no Cargo package changed", False)]
    return lints + tests


def _first_match(changed: Iterable[str], predicate) -> str:
    return next((path for path in sorted(changed) if predicate(path)), "")


def builds_nothing(command: str) -> bool:
    """Whether a command runs a check instead of a build.

    The executables decide it, not the suite name: an interpreter reads a script, and a wrapper
    may start a build, so every executable the command names must be a known free one.
    """

    # `punctuation_chars` makes the lexer cut a separator out of the word it is glued to, so a
    # command with no space before its separator reports both executables and not one.
    lexer = shlex.shlex(command.replace("\n", " ; "), posix=True, punctuation_chars=True)
    lexer.whitespace_split = True
    lexer.commenters = ""
    try:
        words = list(lexer)
    except ValueError:
        return False
    executables, expect = [], True
    tokens = iter(words)
    for word in tokens:
        if word in SEPARATORS:
            expect = True
        elif expect and "=" in word and not word.startswith(("./", "/")):
            continue  # an environment prefix, not the executable
        elif expect:
            if word == "uv":
                if next(tokens, None) != "run":
                    return False
                word = next(tokens, None)
                while word in {"--locked", "--group"}:
                    if word == "--group":
                        next(tokens, None)
                    word = next(tokens, None)
            executables.append(word)
            expect = False
    return bool(executables) and all(word in FREE_EXECUTABLES for word in executables)


def _suite_gate(unit: test_plan.Unit) -> Gate | None:
    """The line of one selected suite that no gate does the work of, or None when CI runs it."""

    if unit.platforms and test_plan.host_platform() not in unit.platforms:
        return Gate(unit.command, f"{unit.id} runs only on {', '.join(unit.platforms)}", False)
    if builds_nothing(unit.command):
        return Gate(unit.command, f"{unit.id} builds nothing", True)
    return None


def plan(
    changed: Sequence[str],
    *,
    packages: Mapping[str, test_plan.Package],
    selected: Sequence[test_plan.Unit],
) -> list[Gate]:
    """The gates the changed paths select, in the order they run.

    `selected` holds the units the test plan selects. A gate that runs does the work of the suite it
    names in `covered_by`, so that suite gets no line of its own.
    """

    policy = _first_match(
        changed,
        lambda path: test_plan.is_policy_path(path)
        or any(test_plan.glob_matches(path, pattern) for pattern in TEST_SOURCE_PATTERNS),
    )
    docs = _first_match(changed, lambda path: path.startswith(DOCS))
    manifest = _first_match(changed, lambda path: Path(path).name in {"Cargo.toml", "Cargo.lock"})

    gates = _format_gates(changed)
    gates.append(
        Gate(
            "obc suites check",
            f"test policy or test source changed: {policy}" if policy else "no test source or test policy changed",
            bool(policy),
        )
    )
    gates.append(
        Gate(
            DOCS_CHECK,
            f"documentation changed: {docs}" if docs else f"nothing under {DOCS} changed",
            bool(docs),
            covered_by="ci.docs",
        )
    )
    # The licence script is called directly and not through its `obc` task: the task adds no
    # setup, and this is the command CI declares.
    gates.append(
        Gate(
            "tools/licenses/gen-third-party.sh --check",
            f"a Cargo manifest changed: {manifest}" if manifest else "no Cargo manifest changed",
            bool(manifest),
            covered_by="ci.licenses",
        )
    )
    gates.extend(_package_gates(changed, packages))
    spoken = {gate.covered_by for gate in gates if gate.run and gate.covered_by}
    rest = [unit for unit in selected if unit.id not in spoken]
    suites = {unit.id: _suite_gate(unit) for unit in rest if unit.command}
    gates.extend(gate for gate in suites.values() if gate)
    left = [unit.id for unit in rest if not suites.get(unit.id)]
    if left:
        gates.append(Gate("left to CI", f"CI runs {len(left)} selected unit(s): {', '.join(left)}", False))
    return gates


def render(gates: Sequence[Gate], changed: Sequence[str], base: str) -> str:
    lines = [f"obc ready: base {base}, {len(changed)} changed path(s)", ""]
    for gate in gates:
        lines.append(f"{'run ' if gate.run else 'skip'}  {gate.command}")
        lines.append(f"        {gate.reason}")
    running = sum(gate.run for gate in gates)
    lines.append("")
    lines.append(f"{running} gate(s) to run, {len(gates) - running} skipped")
    return "\n".join(lines)


def git_status(root: Path) -> dict[str, str]:
    """Each path Git reports as changed, mapped to its status code."""

    result = subprocess.run(
        ["git", "status", "--porcelain"], cwd=root, check=True, capture_output=True, text=True
    )
    return {line[3:]: line[:2] for line in result.stdout.splitlines() if line[3:]}


def rewritten(before: Mapping[str, str], after: Mapping[str, str]) -> list[str]:
    return sorted(path for path, state in after.items() if before.get(path) != state)


def run_gates(gates: Sequence[Gate], root: Path, status=git_status) -> tuple[int, list[str]]:
    """Run the selected gates, and report the files the writing gates rewrote."""

    writing = [index for index, gate in enumerate(gates) if gate.run and gate.writes]
    before = status(root) if writing else {}
    changed: list[str] = []
    for index, gate in enumerate(gates):
        if not gate.run:
            continue
        print(f"\nrunning  {gate.command}", flush=True)
        if subprocess.run(["bash", "-c", gate.command], cwd=root).returncode != 0:
            print(f"\nfailed   {gate.command}", file=sys.stderr)
            print("repeat it alone with:", file=sys.stderr)
            print(f"  {gate.command}", file=sys.stderr)
            return 1, []
        if writing and index == writing[-1]:
            changed = rewritten(before, status(root))
    return 0, changed


def surfaces(changed: Iterable[str]) -> list[str]:
    return sorted({path.split("/")[0] if "/" in path else "(repository root)" for path in changed})


def skeleton(changed: Sequence[str]) -> str:
    lines = [
        "",
        "pull request skeleton",
        "",
        f"Surfaces: {', '.join(surfaces(changed)) or 'none'}",
        "Requirements: <SYS-nnn, or `none`>",
    ]
    return "\n".join(lines)


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Run the gates a change selects")
    parser.add_argument("--base", default="origin/develop")
    parser.add_argument("--dry-run", action="store_true", help="print the plan and stop")
    args = parser.parse_args(argv)

    root = test_plan.repository_root().resolve()
    try:
        graph, document, units = test_plan.load(root)
        committed, deleted = test_plan.git_changed_paths(root, args.base, "HEAD")
        changed = sorted(set(committed) | set(test_plan.working_tree_paths(root)))
        deleted.update(path for path in changed if not (root / path).exists())
        definitions = test_plan.changed_suite_ids(root, args.base, document) if "tools/testing/suites.toml" in changed else ()
        selection = test_plan.select(units, graph, changed, deleted=deleted, changed_suites=definitions, base=args.base)
        # An unowned path selects nothing, so the plan would otherwise report a quiet all-clear.
        for error in selection.errors:
            print(f"selection error: {error}", file=sys.stderr)
        if selection.errors:
            return 1
        gates = plan(changed, packages=graph.packages, selected=selection.selected)
    except test_plan.PlanError as exc:
        print(f"obc ready failed:\n{exc}", file=sys.stderr)
        return 1
    print(render(gates, changed, args.base))
    if args.dry_run:
        print("\ndry run: nothing was executed")
        return 0
    code, formatted = run_gates(gates, root)
    if code:
        return code
    if formatted:
        # The gates passed, but the tree is no longer the tree that was about to be pushed.
        print("\nthe format gate rewrote:", file=sys.stderr)
        for path in formatted:
            print(f"  {path}", file=sys.stderr)
        print("commit these files, then run obc ready again.", file=sys.stderr)
        return 1
    print(skeleton(changed))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
