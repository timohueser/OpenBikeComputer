"""The offline fonts keep the glyph ranges that the labels of the map draw."""

import unittest

from tools import planner_grid_fonts as fonts


class GlyphRanges(unittest.TestCase):
    def test_each_text_adds_the_ranges_of_its_characters_and_of_its_upper_case(self):
        # One pass over the texts: the step folds them in as it reads the tiles.
        texts = iter(["Bern", "Zürich", "", "ſ", "Αθήνα", "القاهرة"])
        # ſ is in range 1 and its upper case S in range 0; Arabic adds its presentation forms.
        self.assertEqual(fonts.glyph_ranges(texts), {0, 1, 3, 6, 251, 252, 253, 254})
        self.assertEqual(fonts.glyph_ranges(["", "Bern"]), {0})
        self.assertEqual(fonts.glyph_ranges([""]), set())


if __name__ == "__main__":
    unittest.main()
