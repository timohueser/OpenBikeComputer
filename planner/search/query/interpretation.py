"""Diagnostic parser and submitted planner scores on the same development tasks."""
import argparse
import json
import math
import subprocess
from collections import Counter, defaultdict
from hashlib import sha256
from pathlib import Path

from development import cases
from evaluate import HERE
from schema import canonical, validate

MODEL = {
    "labels.json": "f0f50354f70c53a1868d8143abc271145d7d4bb968b7e690fb1a0fb9d428215a",
    "tokenizer.json": "d4d69ce59d919e367d1718870255d514cd682b73e4cd17bc17bc874b36abb939",
    "model.int8.onnx": "95472915f4d0d488a5c2cc33c4b7e4ef1c4d37a195e15f0ecacd41d5a68ddac3",
}


def differences(gold, actual, prefix=""):
    for key, value in gold.items():
        if key == "type" or key == "ignored" and not value:
            continue
        if key not in actual or key == "ignored" and not actual[key]:
            yield prefix + key, "dropped"
        elif isinstance(value, dict):
            yield from differences(value, actual[key], prefix + key + ".")
        elif value != actual[key]:
            yield prefix + key, "changed"


def score(row, result):
    expected = row["request"]
    gold = canonical(expected)
    parser = row.get("parsed")
    standalone = canonical(parser) == gold if parser else None
    answer = result.get("submitted", {})
    actual = result.get("request", {})
    final = canonical(actual) if actual else {}
    invoked = result.get("invoked", False)
    fallback = bool(answer.get("notice"))
    unsupported = gold["type"] == "none"
    changes = answer.get("changes", [])
    refused = fallback and invoked and parser is not None and parser["type"] == "none"
    exact = gold == final
    ignored = " ".join(actual.get("ignored", [])).casefold()
    flagged = all(s.casefold() in ignored for s in expected.get("ignored", []))
    crash = bool(result.get("crash") or invoked and row.get("parserError"))
    correct = not crash and (refused if unsupported else exact and flagged)
    accepted = bool(actual) and not fallback and not ignored and actual["type"] != "none"
    edit = gold["type"] in ("split", "add_point")
    edit_ok = False
    if edit and len(changes) == 1 and changes == result.get("resolved", {}).get("changes"):
        change = changes[0]
        if gold["type"] == "split":
            edit_ok = change["op"] == "split" and change["count"] == gold["days"]
        elif change["op"] == "add_point" and change["kind"] == gold.get("kind") == "stop":
            point = change["point"]
            edit_ok = any(point.get("source") == p["source"] and point.get("kind") == p["kind"]
                          for p in result["allow"])
    wrong_edit = bool(changes) and not (correct and edit_ok)
    if crash:
        stage = "crash"
    elif not correct:
        if not invoked:
            stage = "length" if len(row["text"]) > 80 else "bypass"
        elif row["overflow"]:
            stage = "overflow"
        elif standalone:
            stage = "afterParser"
        else:
            stage = "parser"
    elif wrong_edit or edit and not changes:
        stage = "edit"
    elif result.get("top1") is False or unsupported and answer["count"]:
        stage = "destination"
    else:
        stage = "ok"
    diff = dict(differences(gold, final))
    return dict(standalone=standalone, invoked=invoked, inferred=invoked and not row.get("overflow", False),
                fallback=fallback, exact=exact, top1=result.get("top1"),
                dropped=[k for k in diff if diff[k] == "dropped"], changed=[k for k in diff if diff[k] == "changed"],
                ignoredMismatch=not flagged,
                unsupported=unsupported, acceptedUnsupported=unsupported and accepted,
                silent=not correct and accepted, wrongEdit=wrong_edit, silentEdit=wrong_edit and accepted, crash=crash,
                interpreted=correct, passed=stage == "ok", stage=stage)


def wilson(success, n):
    z = 1.96
    mid = success + z*z/2
    delta = z * math.sqrt(success*(n-success)/n + z*z/4)
    return [round(v/(n+z*z), 4) for v in (mid-delta, mid+delta)]


def summarize(rows):
    groups = defaultdict(list)
    for row in rows:
        lang, family = row["lang"], row["family"]
        for key in (lang, "family/"+family, lang+"/"+family):
            groups[key].append(row)
    for key, items in groups.items():
        counts = {field: sum(bool(r[field]) for r in items) for field in (
            "standalone", "invoked", "inferred", "fallback", "exact", "dropped", "changed", "ignoredMismatch", "top1",
            "unsupported", "acceptedUnsupported", "silent", "wrongEdit", "silentEdit", "crash", "interpreted", "passed")}
        counts["parserN"] = sum(r["standalone"] is not None or "parserError" in r for r in items)
        counts["topN"] = sum(r["top1"] is not None for r in items)
        counts["parserCrashes"] = sum("parserError" in r for r in items)
        counts["stages"] = Counter(r["stage"] for r in items)
        if "/" not in key:
            tasks = {r["group"] for r in items}
            passed = len(tasks - {r["group"] for r in items if not r["passed"]})
            counts.update(tasks=[passed, len(tasks)], illustrative95=wilson(passed, len(tasks)))
        yield dict(group=key, n=len(items), **counts)


def main():
    from runtime import Parser

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--candidate", type=Path, help="Local int8 export to replay in place of the pin")
    parser.add_argument("--blind", type=Path, help="Frozen external tasks for the Swiss index")
    args = parser.parse_args()
    candidate = args.candidate
    model = Parser(candidate or HERE.parent / "data/model")
    if candidate is None and model.identity != MODEL:
        raise ValueError("Expected the pinned query model. Run planner/search/setup.py.")
    runner = ["node", HERE.parent / "test/interpretation.mjs"]
    if args.blind:
        from blind import prompts
        rows = list(prompts(args.blind))
        runner.append("--swiss")
        sample = "external Swiss tasks"
    else:
        rows = list(cases())
        sample = "synthetic unreviewed development"
    sample_hash = sha256(json.dumps(rows, sort_keys=True).encode()).hexdigest()
    for row in rows:
        validate(row["request"])
        text = row["text"]
        row["overflow"] = bool(model.tokenizer.encode(text).overflowing)
        if len(text) <= 80:
            try:
                row["prediction"] = {}
                row["parsed"] = model.parse(text, trace=row["prediction"])["request"]
            except Exception as error:
                row["parserError"] = repr(error)
    lines = subprocess.check_output(runner, input=json.dumps(rows), text=True).splitlines()
    print(json.dumps({**json.loads(lines[0]), "model": model.identity, "sample": sample, "sampleHash": sample_hash,
                      "schema": sha256((HERE / "contract.json").read_bytes()).hexdigest()}))
    for row, line in zip(rows, lines[1:], strict=True):
        result = json.loads(line)
        if result["id"] != row["id"]:
            raise ValueError("Mismatched fixture results")
        row.update(score(row, result))
        print(json.dumps({**row, "planner": result}, ensure_ascii=False))
    for counts in summarize(rows):
        print(json.dumps(counts))
    if any(r["crash"] or "parserError" in r for r in rows):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
