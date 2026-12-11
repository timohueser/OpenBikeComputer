import importlib.util
import sys
import unittest
from pathlib import Path


MODULE_PATH = Path(__file__).parents[1] / "check_style_literals.py"
SPEC = importlib.util.spec_from_file_location("check_style_literals", MODULE_PATH)
guard = importlib.util.module_from_spec(SPEC)
assert SPEC.loader is not None
sys.modules[SPEC.name] = guard
SPEC.loader.exec_module(guard)

SVELTE = """<script>const ink = '#123456';</script>
<p style="color: #abc"></p>
<style>
    a { color: #fff; }
    /* #000 */ b[fill="#abc"] { transition: color 1s cubic-bezier(0, 0, 1, 1); mask: url(#cafe) linear-gradient(red, transparent); }
    c { color: rgb(1 2 3 / 0.5); animation-timing-function: linear(0, 1); background: var(--panel); }
</style>
"""


class StyleLiteralTests(unittest.TestCase):
    def test_reads_the_colours_and_curves_of_a_style_block_only(self):
        self.assertEqual(list(guard.hits("Card.svelte", SVELTE)), [
            (4, "#fff"), (5, "cubic-bezier(0, 0, 1, 1)"), (6, "rgb(1 2 3 / 0.5)"), (6, "linear(0, 1)"),
        ])


if __name__ == "__main__":
    unittest.main()
