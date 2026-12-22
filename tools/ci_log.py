#!/usr/bin/env python3
"""`obc ci` — the failures of one CI run, and nothing else.

The raw log of one red job is about a megabyte, nearly all of it passing tests, compiler
progress, runner timestamps and colour codes. A reader needs the failed step's name and the
lines just before its `##[error]` marker. That is what this prints, per failed job, from the
latest `ci.yml` run of the current branch unless a run id, a pull request or a branch is named.

Exit status: 0 the run passed, 1 it failed, 3 it is not finished, 4 its only failures are jobs
that got no runner. `rerun-no-runner.yml` re-runs on 4.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from typing import Iterable, Mapping, Sequence

WORKFLOW = "ci.yml"
RUN_FIELDS = "databaseId,status,conclusion,url,displayTitle"

#: The runner prefixes every line with an ISO timestamp; tools colour their output.
TIMESTAMP = re.compile(r"^\d{4}-\d\d-\d\dT[\d:.]+Z ")
ANSI = re.compile(r"\x1b\[[0-9;]*[A-Za-z]")
ERROR = "##[error]"

#: The annotation on a job that GitHub cancels because no hosted runner took it. The conclusion
#: is `cancelled`, as for a superseded run, so only this text tells the two apart.
NOT_ACQUIRED = "was not acquired by Runner"
#: The final gate of `ci.yml`. It fails because another job did.
GATE = "ci"


class GhError(RuntimeError):
    """A `gh` call failed."""

#: Progress lines: they never explain a failure, and they are most of the log.
NOISE = re.compile(
    r"^\s*("
    r"PASS \[|SKIP \[|Compiling |Checking |Downloaded |Downloading |Fresh |Blocking |"
    r"Generated XML report:|##\[endgroup\]|##\[debug\]"
    r")"
)


def clean(line: str) -> str:
    return ANSI.sub("", TIMESTAMP.sub("", line.rstrip("\r\n")))


def excerpts(log: str, lines: int) -> list[list[str]]:
    """The kept lines before each error marker, as windows; overlapping windows are merged."""
    kept = [line for line in map(clean, log.splitlines()) if not NOISE.match(line)]
    marks = [index for index, line in enumerate(kept) if line.startswith(ERROR)]
    windows: list[list[int]] = []
    for mark in marks:
        start = max(0, mark - lines)
        if windows and start <= windows[-1][1] + 1:
            windows[-1][1] = mark
        else:
            windows.append([start, mark])
    return [kept[start : end + 1] for start, end in windows]


def gh(*arguments: str) -> str:
    result = subprocess.run(["gh", *arguments], capture_output=True, text=True)
    if result.returncode != 0:
        raise GhError(f"gh {' '.join(arguments[:2])} failed: {result.stderr.strip()}")
    return result.stdout


def current_branch() -> str:
    return subprocess.run(
        ["git", "branch", "--show-current"], capture_output=True, text=True, check=True
    ).stdout.strip()


def latest_run(branch: str) -> dict:
    runs = json.loads(gh("run", "list", "--workflow", WORKFLOW, "--branch", branch, "--limit", "1", "--json", RUN_FIELDS))
    if not runs:
        sys.exit(f"obc ci: no {WORKFLOW} run for branch {branch}")
    return runs[0]


def run_by_id(run_id: str) -> dict:
    return json.loads(gh("run", "view", run_id, "--json", RUN_FIELDS))


def run_jobs(run_id: int | str) -> list[dict]:
    payload = json.loads(gh("api", f"repos/{{owner}}/{{repo}}/actions/runs/{run_id}/jobs?per_page=100"))
    return payload["jobs"]


def no_runner(jobs: Iterable[Mapping]) -> list[str]:
    """The names of the jobs that GitHub cancelled because it had no runner for them."""
    names = []
    for job in jobs:
        if job["conclusion"] != "cancelled" or job["runner_name"] or job["steps"]:
            continue
        notes = json.loads(gh("api", f"repos/{{owner}}/{{repo}}/check-runs/{job['id']}/annotations"))
        if any(NOT_ACQUIRED in note["message"] for note in notes):
            names.append(job["name"])
    return names


def only_no_runner(jobs: Iterable[Mapping], lost: Sequence[str]) -> bool:
    """Whether every job that did not succeed is a lost one, or the gate that reports it."""
    return bool(lost) and all(
        job["conclusion"] in {"success", "skipped"} or job["name"] in {GATE, *lost} for job in jobs
    )


def job_log(job_id: int) -> str:
    # gh 2.102 refuses a log with escape sequences without the flag; `clean` removes them.
    return gh("api", "--allow-escape-sequences", f"repos/{{owner}}/{{repo}}/actions/jobs/{job_id}/logs")


def render(run: dict, jobs: Sequence[dict], lost: Sequence[str], lines: int) -> Iterable[str]:
    state = run["conclusion"] or run["status"]
    yield f"run {run['databaseId']} {state} — {run['displayTitle']}"
    yield run["url"]
    if lost:
        yield f"no runner: {', '.join(lost)} — GitHub had no free runner, so no step ran"
    if only_no_runner(jobs, lost):
        yield "no test failed; the run needs a re-run of its failed jobs"
        return
    jobs = [job for job in jobs if job["conclusion"] == "failure"]
    if not jobs:
        yield "no failed job"
        return
    yield "failed jobs: " + ", ".join(job["name"] for job in jobs)
    for job in jobs:
        steps = [step["name"] for step in job["steps"] if step["conclusion"] == "failure"]
        yield ""
        yield f"── {job['name']} / {', '.join(steps) or 'no failed step'} ──"
        windows = excerpts(job_log(job["id"]), lines)
        if not windows:
            yield "(no error marker in the log)"
        for index, window in enumerate(windows):
            if index:
                yield "…"
            yield from window


def report(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="obc ci", description=__doc__.splitlines()[0])
    parser.add_argument("run", nargs="?", help="a run id; default: the latest run of the branch")
    parser.add_argument("--pr", help="the latest run of this pull request's branch")
    parser.add_argument("--branch", help="the latest run of this branch")
    parser.add_argument("--lines", type=int, default=40, help="kept lines before each error marker")
    args = parser.parse_args(argv)
    if args.lines < 0:
        parser.error("--lines must be zero or greater")

    if args.run:
        run = run_by_id(args.run)
    else:
        branch = args.branch or current_branch()
        if args.pr:
            branch = json.loads(gh("pr", "view", args.pr, "--json", "headRefName"))["headRefName"]
        run = latest_run(branch)
    jobs = run_jobs(run["databaseId"]) if run["status"] == "completed" else []
    lost = no_runner(jobs)
    for line in render(run, jobs, lost, args.lines):
        print(line)
    if run["status"] != "completed":
        return 3
    if run["conclusion"] == "success":
        return 0
    return 4 if only_no_runner(jobs, lost) else 1


def main(argv: Sequence[str] | None = None) -> int:
    try:
        return report(argv)
    except GhError as exc:
        sys.exit(f"obc ci: {exc}")


if __name__ == "__main__":
    sys.exit(main())
