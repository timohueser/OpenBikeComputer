#!/usr/bin/env python3
"""Fail when a style holds a colour or a motion curve of its own instead of a token of the look.

Reads the `.css` files and the `<style>` blocks of `.svelte` files, without comments, strings and
`url()`. Named colours are not read: a name is the plain way to write a mask, whose colour never shows.
"""

import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SCOPE = ("builder/web/src", "docs/assets")
LITERAL = re.compile(r"(?<![\w-])(?:#(?:[0-9a-fA-F]{8}|[0-9a-fA-F]{6}|[0-9a-fA-F]{3,4})\b"
                     r"|(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch|color|cubic-bezier|linear)\([^)]*\))")
QUIET = re.compile(r"/\*.*?\*/|\"[^\"\n]*\"|'[^'\n]*'|url\([^)]*\)", re.S)
STYLE = re.compile(r"<style[^>]*>(.*?)</style>", re.S)
# A file, or a directory that ends in /: the literals it may hold (none named: any), and why.
EXCEPTIONS = {
    "docs/assets/theme.css": ((), "the tokens"),
    "builder/web/src/styles/tokens.css": ((), "the tokens"),
    "builder/web/src/styles/data.css": ((), "the operator page"),
    "builder/web/src/components/data/": ((), "the operator page"),
    "builder/web/src/styles/shell.css": (("#fff", "rgb(28 27 20 / 0.85)", "rgb(28 27 20 / 0.35)"), "the route pins"),
    "builder/web/src/lib/map/coverage-map.css": (("#808080",), "the neutral grey of a saturation blend"),
    "builder/web/src/pages/Home.svelte": (("rgb(28 27 20 / 0.5)", "rgb(58 70 64)", "rgb(255 255 255)", "rgb(0 0 0 / 0.45)",
                                           "rgb(255 255 255 / 0.4)"), "on a photograph"),
    "builder/web/src/pages/home/View.svelte": (("rgb(22 21 15 / 0.66)", "rgb(22 21 15 / 0.34)"), "on a photograph"),
    "builder/web/src/components/route/PhotoMarks.svelte": (("#fff", "rgb(28 27 20)"), "on a picture or a map"),
    "builder/web/src/lib/covers/CoverPicture.svelte": (("#fff",), "on a picture or a map"),
    "docs/assets/blog.css": (("rgba(26, 34, 20, 0.93)", "rgba(36, 51, 28, 0.35)", "rgba(28, 27, 20, 0.8)"), "on a photograph"),
    "builder/web/src/pages/home/Drawer.svelte": (("#f4f2eb", "#cc2a93"), "the drawn device's screen"),
    "builder/web/src/pages/device/Drawing.svelte": (("#fff", "#b9bfae"), "the drawn device's screen"),
    "docs/assets/docs.css": (("#fff",), "the numbers on a diagram's dots"),
    "docs/assets/parts.css": (("cubic-bezier(0.4, 0, 0.6, 1)",), "the sway of the busy bar"),
}


def hits(path: str, text: str):
    """Each (line, literal) of the styles of a file."""
    blocks = [(m.start(1), m[1]) for m in STYLE.finditer(text)] if path.endswith(".svelte") else [(0, text)]
    for start, css in blocks:
        for m in LITERAL.finditer(QUIET.sub(lambda q: re.sub(r"[^\n]", " ", q[0]), css)):
            yield text.count("\n", 0, start + m.start()) + 1, m[0]


def allowed(path: str, literal: str) -> bool:
    return any((path == key or key.endswith("/") and path.startswith(key)) and (not literals or literal in literals)
               for key, (literals, _) in EXCEPTIONS.items())


def main() -> int:
    paths = subprocess.check_output(["git", "-C", str(ROOT), "ls-files", *SCOPE], text=True).splitlines()
    found = [f"  {path}:{line}: {literal}" for path in paths if path.endswith((".css", ".svelte"))
             for line, literal in hits(path, (ROOT / path).read_text()) if not allowed(path, literal)]
    if found:
        print("style literals: make each a token of docs/assets/theme.css or builder/web/src/styles/tokens.css,"
              " or give its file and reason in EXCEPTIONS of tools/check_style_literals.py:", *found, sep="\n", file=sys.stderr)
    return 1 if found else 0


if __name__ == "__main__":
    raise SystemExit(main())
