"""Purchasing quantities, incomplete quotes and reel constraints."""

import csv
from decimal import Decimal
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from hardware import bom


def part(board, qty, mpn="R1", prices="1:0.12;50:0.08;1000@1000:0.04"):
    return {"Board": board, "Reference": "R1", "Qty": str(qty), "Value": "10k",
            "Manufacturer": "Maker", "MPN": mpn, "Price breaks EUR": prices,
            "Price source": "https://www.mouser.de/example", "Price checked": "2026-10-02"}


class HardwareBomTests(unittest.TestCase):
    def test_native_exports_include_every_board_and_all_pdf_sheets(self):
        def cli(command, check):
            output = Path(command[command.index("--output") + 1])
            if command[3] == "bom":
                row = part("", 1)
                row.pop("Board")
                with output.open("w", newline="") as stream:
                    writer = csv.DictWriter(stream, fieldnames=row)
                    writer.writeheader()
                    writer.writerow(row)
            else:
                self.assertNotIn("--pages", command)
                output.write_bytes(b"%PDF-1.5")

        with tempfile.TemporaryDirectory() as tmp, patch.object(bom.subprocess, "run", side_effect=cli) as run:
            output = Path(tmp)
            content = bom.export(output, "kicad-cli", schematics=True)
            self.assertEqual(run.call_count, 4)
            for board in bom.BOARDS:
                for suffix in ("csv", "pdf"):
                    name = f"{board}.{suffix}"
                    self.assertTrue((output / name).is_file())
                    self.assertIn(f'href="{name}"', content)
            self.assertNotIn("<html", content)
            self.assertIn('href="purchasing.csv"', content)
            with (output / "purchasing.csv").open(encoding="utf-8-sig") as stream:
                rows = list(csv.DictReader(stream))
            self.assertEqual({row["Board"] for row in rows}, {*bom.BOARDS, "Off-board"})
            for board in bom.BOARDS:
                with (output / f"{board}.csv").open(encoding="utf-8-sig") as stream:
                    self.assertNotIn("LS021B7DD02", [r["MPN"] for r in csv.DictReader(stream)])
            panel, = [r for r in rows if r["MPN"] == "LS021B7DD02"]
            self.assertEqual(panel["Qty / 3 devices"], "3")
            self.assertTrue(panel["Line EUR / 3 devices"])
            order, = [r for r in bom.order_lines(rows, 3, "Mouser")
                      if r["Manufacturer Part Number"] == panel["MPN"]]
            self.assertEqual((order["Supplier"], order["Quantity"]), ("DigiKey", 3))

    def test_shared_parts_reach_break_with_combined_board_quantity(self):
        main, usb = bom.cost_rows([part("main", 2), part("usb", 3)])
        self.assertEqual(main["Unit EUR / 10 devices"], "0.08")
        self.assertEqual(usb["Unit EUR / 10 devices"], "0.08")
        self.assertEqual(main["Line EUR / 10 devices"], "1.60")
        self.assertEqual(usb["Line EUR / 10 devices"], "2.40")
        self.assertEqual(main["Line EUR / 1000 devices"], "80.00")

    def test_reel_discount_requires_whole_reels(self):
        breaks = "1:0.12;50:0.08;1000@1000:0.04"
        self.assertEqual(bom.unit_price(breaks, 1500), Decimal("0.08"))
        self.assertEqual(bom.unit_price(breaks, 2000), Decimal("0.04"))
        self.assertIsNone(bom.unit_price("1000@1000:0.04", 10))
        for invalid in ("0:1", "1@0:1", "1:NaN", "1:-1"):
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                bom.unit_price(invalid, 1000)

    def test_estimates_round_once_per_purchase_and_exclude_order_spares(self):
        rows = bom.cost_rows([part(board, 1, prices="1:0.005;10:0.004") for board in bom.BOARDS])
        html = bom.report_html(rows)
        for count, total in [(3, "0.03"), (10, "0.08"), (100, "0.80"), (1000, "8.00")]:
            self.assertIn(f"{count:,} devices: Estimated parts total €{total}", html)
            self.assertEqual(sum(Decimal(r[f"Line EUR / {count} devices"]) for r in rows), Decimal(total))

    def test_spares_apply_once_after_grouping_and_reprice_at_order_quantity(self):
        rows = [part("main", 2), part("usb", 1), part("main", 1, "IC1")]
        rows[0].update(Mouser="https://mouser.de/r", DigiKey="https://digikey.de/r")
        rows[2].update(Mouser="https://mouser.de/ic")
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "overrides.csv"
            path.write_text("MPN,Spares,Supplier\nR1,41,DigiKey\n")
            resistor, chip = bom.order_lines(rows, 3, "Mouser", path)
        self.assertEqual((resistor["Required"], resistor["Spares"], resistor["Quantity"]), (9, 41, 50))
        self.assertEqual(resistor["Recorded EUR"], "4.00")
        self.assertEqual(resistor["Supplier"], "DigiKey")
        self.assertEqual((chip["Quantity"], chip["Supplier"]), (3, "Mouser"))
        self.assertEqual(bom.order_lines(rows, 3, "Mouser")[0]["Supplier"], "Mouser")

    def test_lists_are_disjoint_and_unassigned_parts_stay_visible(self):
        rows = [part("main", 1, mpn) for mpn in ("M", "D", "U", "", "")]
        rows[0]["Mouser"] = "https://mouser.de/m"
        rows[1].update(Mouser="https://mouser.de/d", DigiKey="https://digikey.de/d")
        rows[-1]["Reference"] = "L2"
        lines = bom.order_lines(rows, 3, "DigiKey")
        with tempfile.TemporaryDirectory() as tmp, patch("builtins.print"):
            output = Path(tmp)
            bom.write_order(lines, output)
            for name, mpns in [("Mouser", ["M"]), ("DigiKey", ["D"]), ("quote-all", ["M", "D", "U"])]:
                with (output / f"{name}.csv").open(encoding="utf-8-sig") as stream:
                    self.assertEqual(list(csv.reader(stream)), [["Manufacturer Part Number", "Quantity"]] +
                                     [[mpn, "3"] for mpn in mpns])
            with (output / "review.csv").open(encoding="utf-8-sig") as stream:
                self.assertEqual(sum(r["Supplier"] == "Unassigned" for r in csv.DictReader(stream)), 3)

    def test_edited_review_reuses_spares_and_supplier_but_recomputes_order(self):
        rows = [part("main", 1), dict(part("usb", 1, ""), Reference="L2"), part("main", 1, "GPS")]
        rows[0].update(Mouser="https://mouser.de/r", DigiKey="https://digikey.de/r")
        lines = bom.order_lines(rows, 3, "Mouser")
        lines[0].update(Spares=7, Supplier="DigiKey", Quantity=9999)
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "prototype.csv"
            bom.write_csv(path, lines)
            chosen, blank, gps = bom.order_lines(rows, 3, "Mouser", path)
        self.assertEqual((chosen["Quantity"], chosen["Supplier"], chosen["Recorded EUR"]), (10, "DigiKey", "1.20"))
        self.assertEqual((blank["Supplier"], gps["Supplier"]), ("Unassigned", "Unassigned"))

    def test_bad_order_overrides_cannot_silently_change_the_cart(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "overrides.csv"
            for invalid in ("R1,-1,", "R1,1.2,", "R2,1,", "R1,1,\nR1,1,", "R1,1,DigiKey", "R1,1"):
                with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                    path.write_text(f"MPN,Spares,Supplier\n{invalid}\n")
                    bom.order_lines([part("main", 1)], 3, "Mouser", path)
        with self.assertRaisesRegex(ValueError, "Ambiguous"):
            bom.order_lines([part("main", 1), dict(part("usb", 2), Manufacturer="Other")], 3, "Mouser")

    def test_conflicting_or_unattributed_prices_stop_export(self):
        with self.assertRaisesRegex(ValueError, "Conflicting prices"):
            bom.cost_rows([part("main", 1), part("usb", 1, prices="1:0.2")])
        unattributed = part("main", 1)
        unattributed["Price source"] = ""
        with self.assertRaisesRegex(ValueError, "lacks source"):
            bom.cost_rows([unattributed])

    def test_unknown_quote_is_blank_and_report_never_calls_subtotal_total(self):
        rows = bom.cost_rows([part("main", 1), part("usb", 1, mpn="<unquoted>", prices="")])
        self.assertEqual(rows[1]["Line EUR / 10 devices"], "")
        rows[1]["Capacitance at bias"] = ">=5uF"
        reviews = {key: f"Internal {key}" for key in
                   ("Selection notes", "Sourcing notes", "Tuning", "Footprint status", "Design status")}
        rows[1].update(reviews)
        with tempfile.TemporaryDirectory() as tmp:
            bom.write_report(rows, Path(tmp))
            html = (Path(tmp) / "index.html").read_text()
            self.assertIn("Known-price subtotal", html)
            self.assertNotIn("Estimated parts total", html)
            self.assertIn("1 unpriced rows", html)
            self.assertIn("&lt;unquoted&gt;", html)
            self.assertNotIn('>Review</th>', html)
            for note in reviews.values():
                self.assertNotIn(note, html)
            with (Path(tmp) / "purchasing.csv").open(encoding="utf-8-sig") as stream:
                exported = list(csv.DictReader(stream))
            self.assertEqual(exported[1]["Capacitance at bias"], ">=5uF")
            for key, note in reviews.items():
                self.assertEqual(exported[1][key], note)


if __name__ == "__main__":
    unittest.main()
