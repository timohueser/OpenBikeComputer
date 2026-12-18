"""Inspect the released rows in place. No generator, weights or rider logs."""
import ast
import hashlib
import json
import re
import subprocess
import tarfile
import unicodedata
from collections import Counter

import schema
from development import LANGS, cases
from evaluate import HERE, load_testset
from speed.common import HELDOUT, QUERIES, SPEED, load_sentences
from words import split

ARCHIVE = HERE.parent / "data/training/query-parser-v2-data.tar.gz"
SHA256 = "9fb041bc59907010a9df979fc63b30f66a30b5e2b5b7c7d8e632fc711e521141"
SPIKE = "9cae63a535c43544823f0c5415253e15ffcdbc35:spike/query-parser/"


def archive():
    if hashlib.sha256(ARCHIVE.read_bytes()).hexdigest() != SHA256:
        raise ValueError(f"{ARCHIVE} differs from the v2 release")
    with tarfile.open(ARCHIVE) as tar:
        return {part: [dict(json.loads(line), id=f"{lang}-{i}") for lang in LANGS
                       for i, line in enumerate(tar.extractfile(f"data/{part}/{lang}.jsonl"), 1)]
                for part in ("train", "dev")}


def norm(text):
    return " ".join(unicodedata.normalize("NFC", text).casefold().split())


def names(value):
    if isinstance(value, dict):
        for key, child in value.items():
            if key == "name":
                yield norm(child)
            else:
                yield from names(child)
    elif isinstance(value, list):
        for child in value:
            yield from names(child)


def pattern(row):
    text = norm(row["text"])
    for name in sorted(names(row["request"]), key=len, reverse=True):
        text = text.replace(name, "@")
    return row["lang"], row["request"]["type"], re.sub(r"\d+(?:[.,]\d+)?", "#", text)


def profile(rows):
    counts = Counter()
    tokens = Counter(w.casefold() for row in rows for w, *_ in split(row["text"]) if w.isalpha())
    # No per-row noise flags survive. Look for adjacent swaps of frequent words.
    swaps = {w[:i] + w[i+1] + w[i] + w[i+2:] for w, n in tokens.items() if n >= 20 and len(w) >= 5
             for i in range(len(w)-1) if w[i] != w[i+1]}
    for row in rows:
        r = row["request"]
        counts[row.get("intent", r["type"])] += 1
        counts.update("where." + k for k in r.get("where", {}))
        counts.update("has." + k for k in r.keys() - {"type", "what", "where"})
        try:
            schema.validate(r)
        except schema.Invalid:
            counts["unsupported"] += 1
            reason = r.get("goal", "route") if r["type"] == "route" else r["type"]
            counts["unsupported." + reason] += 1
        text = row["text"]
        words = [w.casefold() for w, *_ in split(text) if any(c.isalnum() for c in w)]
        counts["short"] += len(words) <= 2
        counts["possibleSwap"] += any(w in swaps and tokens[w] <= 2 for w in words)
        counts["compound"] += any(re.search(r"[\s-]", n) for n in names(r))
        counts["multiKind"] += r["type"] == "places" and len(r["what"]) > 1
        counts["nonLatin"] += any(c.isalpha() and "LATIN" not in unicodedata.name(c, "") for c in text)
    return dict(n=len(rows), repeats=len(rows)-len({norm(r["text"]) for r in rows}),
                patterns=len(set(map(pattern, rows))), **counts)


def decoder_inputs(source):
    """Read the input columns only. Never count strings from expected request dictionaries."""
    def plain(text):
        return re.sub(r"\[([^]|]+)\|[A-Z_]+\]", r"\1", text)

    for node in ast.walk(ast.parse(source)):
        match node:
            case ast.Tuple(elts=[ast.Constant(intent), ast.Constant(markup), _]) if intent in schema.INTENTS:
                yield plain(markup)
            case ast.Call(func=ast.Attribute(attr="parametrize"), args=[ast.Constant(fields), ast.List(elts=items)]):
                for item in items:
                    text = (item.elts[0] if isinstance(item, ast.Tuple) else item).value
                    yield "restaurant " + text if fields.startswith("scope,") else plain(text)
            case ast.Call(func=ast.Name(id="test_decode"), args=[_, ast.Constant(markup), *_]):
                yield plain(markup)
            case ast.Call(func=ast.Name(id="tag" | "Span"), args=[ast.Constant(text), *_]):
                yield plain(text)
            case ast.Assign(targets=[ast.Name(id="script")], value=ast.Constant(script)):
                # The spike's hash-seed check embeds its prompts in a Python subprocess.
                for child in ast.walk(ast.parse(script)):
                    if isinstance(child, ast.List):
                        yield from ast.literal_eval(child)


def sources(parts):
    timing = load_sentences(QUERIES)
    calibration = (timing + load_sentences(HELDOUT))[:200]
    print(json.dumps({"timing": Counter(l for l, _ in timing), "calibration": Counter(l for l, _ in calibration)}))
    for key, rows in parts.items():
        yield key, [(r["lang"], r["text"]) for r in rows]
    yield "timing", timing
    yield "calibration", calibration
    for key, code in [("decoder", (HERE / "test_decode.py").read_text()),
                      ("spikeFixtures", subprocess.check_output(["git", "show", SPIKE+"test_decode.py"],
                                                                cwd=HERE, text=True))]:
        yield key, [(None, s) for s in decoder_inputs(code)]
    folder = SPEED / "sentences"
    yield "domainWords", [(None, s) for s in (folder / "domain_words.txt").read_text().split()]
    yield "places", [(None, s) for s in (folder / "places.txt").read_text().splitlines()]


def compare(rows, source):
    exact = set(source)
    raw = {s for _, s in source}
    folded = {(lang, norm(s)) for lang, s in source}
    texts = {s for _, s in folded}
    haystack = "\0".join(texts)
    hits = Counter(n=len(rows), source=len(source), substringOnly=0, shortSubstring=0)
    collisions = []
    for row in rows:
        lang, text = row["lang"], row["text"]
        key = norm(text)
        hits["exact"] += text in raw
        hits["normalized"] += key in texts
        hits["sameExact"] += (lang, text) in exact
        hits["sameNormalized"] += (lang, key) in folded
        if (lang, key) in folded:
            hits["same." + row["request"]["type"]] += 1
        if key in texts:
            hits["single"] += len(key.split()) == 1
            hits["literalName"] += key in names(row["request"])
            collisions.append(row["id"])
        elif key in haystack:
            hits["substringOnly"] += 1
            hits["shortSubstring"] += len(key.split()) == 1
    if source[0][0] is None:
        del hits["sameExact"], hits["sameNormalized"]
    return dict(hits, ids=collisions)


def main():
    parts = archive()
    test = load_testset(None)
    for part, rows in {**parts, "test": test}.items():
        for lang in LANGS:
            print(json.dumps({"part": part, "lang": lang, **profile([r for r in rows if r["lang"] == lang])},
                             sort_keys=True))
    samples = {"dev": parts["dev"], "test": test, "development": list(cases())}
    for key, source in sources({**parts, "test": test}):
        for label, rows in samples.items():
            if label == key or label == "dev" and key != "train":
                continue
            stats = compare(rows, source)
            if key == "domainWords":
                terms = {norm(s) for _, s in source}
                stats["sharedWord"] = sum(any(norm(w) in terms for w, *_ in split(r["text"])) for r in rows)
            if key == "places":
                places = {norm(s) for _, s in source}
                stats["sharedEntity"] = sum(bool(places.intersection(names(r["request"]))) for r in rows)
            if key in parts:
                patterns = set(map(pattern, parts[key]))
                entities = {(r["lang"], n) for r in parts[key] for n in names(r["request"])}
                stats["sharedPattern"] = sum(pattern(r) in patterns for r in rows)
                stats["sharedEntity"] = sum(any((r["lang"], n) in entities for n in names(r["request"])) for r in rows)
            print(json.dumps({"sample": label, "against": key, **stats}, sort_keys=True))


if __name__ == "__main__":
    main()
