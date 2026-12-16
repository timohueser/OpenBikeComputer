#!/usr/bin/env python3
"""Combine both KiCad BOMs with separately purchased parts for each device."""

import argparse
from collections import defaultdict
import csv
from decimal import Decimal
from html import escape
from pathlib import Path
import shutil
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parent
BOARDS = ("OBC_PCB", "USB_Baseboard")
TIERS = (3, 10, 100, 1000)
SUPPLIERS = ("Mouser", "DigiKey")
KICAD_CLI = shutil.which("kicad-cli") or shutil.which("/Applications/KiCad/KiCad.app/Contents/MacOS/kicad-cli")


def unit_price(breaks, quantity):
    eligible = []
    for item in filter(None, breaks.split(";")):
        threshold, price = item.split(":")
        minimum, _, multiple = threshold.partition("@")
        minimum, multiple, price = int(minimum), int(multiple or 1), Decimal(price)
        if minimum < 1 or multiple < 1 or not price.is_finite() or price <= 0:
            raise ValueError(f"Invalid price break: {item}")
        if minimum <= quantity and quantity % multiple == 0:
            eligible.append((minimum, price))
    return max(eligible)[1] if eligible else None


def part_groups(rows):
    groups = defaultdict(list)
    for row in rows:
        # Two unselected parts, even with the same value, need separate decisions.
        key = (row["Manufacturer"], row["MPN"]) if row["MPN"] else (row["Board"], row["Reference"], "")
        groups[key].append(row)
    for group in groups.values():
        part = group[0]
        quotes = {(r["Price source"], r["Price breaks EUR"], r["Price checked"]) for r in group}
        if len(quotes) > 1:
            raise ValueError(f"Conflicting prices for {part['MPN']}; edit all instances in KiCad")
        if part["Price breaks EUR"] and not (part["Price source"] and part["Price checked"]):
            raise ValueError(f"Price lacks source or check date: {part['MPN']}")
        yield group, sum(int(r["Qty"]) for r in group)


def cost_rows(rows):
    for group, quantity in part_groups(rows):
        part = group[0]
        for count in TIERS:
            price = unit_price(part["Price breaks EUR"], quantity * count) if part["MPN"] else None
            # Apportion the rounded purchase line across the KiCad rows without losing cents.
            running = Decimal(0)
            for row in group:
                qty = int(row["Qty"]) * count
                before = round(running, 2)
                running += (price or 0) * qty
                row[f"Qty / {count} devices"] = str(qty)
                row[f"Unit EUR / {count} devices"] = str(price) if price is not None else ""
                row[f"Line EUR / {count} devices"] = f"{round(running, 2) - before:.2f}" if price else ""
    return rows


def report_html(rows, schematics=False):
    parts = ['<section class="hardware-bom">']
    if schematics:
        parts.extend(['<h2 id="schematics">Schematics</h2>',
                      '<p>Each PDF contains all sheets for that board. Use the sheet links to navigate.</p>',
                      '<ul><li><a href="OBC_PCB.pdf" download>Main board schematic (PDF)</a></li>',
                      '<li><a href="USB_Baseboard.pdf" download>USB daughterboard schematic (PDF)</a></li></ul>'])
    parts.extend(['<h2 id="components">Components and prices</h2>',
             '<p><a href="purchasing.csv" download>Download combined purchasing CSV</a> · ',
             '<a href="OBC_PCB.csv" download>Main board CSV</a> · ',
             '<a href="USB_Baseboard.csv" download>USB daughterboard CSV</a></p>',
             '<p>Each device includes the parts for both boards and one Sharp display. Bare PCBs, flex,',
             'battery, SD card, enclosure, assembly, shipping and VAT are excluded. DNP parts are excluded.</p>',
             '<p>Prices are recorded estimates, not live quotes. Recheck stock and delivery before ordering.',
             'Price breaks use the combined MPN quantity across both boards. Reel prices apply only to whole reels.',
             'Larger orders use the last eligible price break.',
             'No extra parts, reel fees or assembly losses are included. Blank prices are unknown.</p>'])
    for count in TIERS:
        field = f"Line EUR / {count} devices"
        missing = sum(not row[field] for row in rows)
        total = sum((Decimal(row[field]) for row in rows if row[field]), Decimal(0))
        label = "Known-price subtotal" if missing else "Estimated parts total"
        parts.append(f'<p><strong>{count:,} devices: {label} €{total:,.2f}</strong> '
                     f'(€{total / count:,.2f}/device); {missing} unpriced rows.</p>')
    columns = ["Board / references", "Qty", "Part", "Specifications",
               *(f"{count:,} devices" for count in TIERS), "Suppliers"]
    parts.append('<div class="table-wrap" tabindex="0" role="region" aria-label="Component bill of materials"><table><thead><tr>' +
                 ''.join(f'<th scope="col">{escape(c)}</th>' for c in columns) +
                 '</tr></thead><tbody>')
    for row in rows:
        board = {"OBC_PCB": "Main board", "USB_Baseboard": "USB daughterboard"}.get(row["Board"], row["Board"])
        cells = [escape(board) + '<br>' + escape(row["Reference"].replace(',', ', ')), row["Qty"],
                 escape(row["Value"]) + '<br>' + escape(row["MPN"]) +
                 '<small>' + escape(row["Manufacturer"]) + '</small>']
        specs = ["Footprint", "Voltage", "Tolerance", "Power", "Dielectric", "Rated Current",
                 "Saturation Current", "DCR", "Capacitance at bias", "Capacitance budget",
                 "Load Capacitance", "Frequency tolerance", "Initial tolerance", "ESR"]
        cells.append('<br>'.join(escape(f'{key}: {row[key]}') for key in specs if row.get(key)))
        for count in TIERS:
            price, total = (row[f'{kind} / {count} devices'] for kind in ("Unit EUR", "Line EUR"))
            cells.append(f'{row[f"Qty / {count} devices"]} parts<br>' +
                         (f'€{price} each<br><strong>€{total}</strong>' if price else 'Price unknown'))
        links = []
        for key in ("Mouser", "DigiKey", "Price source", "Alternate source"):
            url = row.get(key, "")
            if url.startswith("https://"):
                links.append(f'<a href="{escape(url, quote=True)}">{key}</a>')
        cells.append('<br>'.join(links) + '<small>' + escape(row.get("Price checked", "")) + '</small>')
        parts.append('<tr>' + ''.join(f'<td>{cell}</td>' for cell in cells) + '</tr>')
    parts.append('</tbody></table></div></section>')
    return '\n'.join(parts)


def write_csv(path, rows, columns=None):
    columns = columns or list(dict.fromkeys(key for row in rows for key in row))
    with path.open("w", newline="", encoding="utf-8-sig") as stream:
        writer = csv.DictWriter(stream, fieldnames=columns)
        writer.writeheader()
        writer.writerows({key: row.get(key, "") for key in columns} for row in rows)


def write_report(rows, output, schematics=False):
    write_csv(output / "purchasing.csv", rows)
    content = report_html(rows, schematics)
    page = ('<!doctype html><html lang="en"><head><meta charset="utf-8">'
            '<meta name="viewport" content="width=device-width,initial-scale=1">'
            '<title>OBC bill of materials</title>'
            '<style>body{font:15px system-ui;margin:2rem;color:#222}'
            'table{border-collapse:collapse;width:100%;min-width:1250px;table-layout:fixed;font-size:13px}'
            'th,td{padding:.6rem;border:1px solid #ccc;text-align:left;vertical-align:top}'
            'th{background:#eee}td{overflow-wrap:anywhere}a{color:#155e75}'
            '.table-wrap{overflow:auto}small{display:block;color:#555;margin-top:.3rem}</style>'
            '</head><body><h1>OBC bill of materials</h1>' + content + '</body></html>')
    (output / "index.html").write_text(page, encoding="utf-8")
    return content


def export_boards(output, kicad_cli, schematics):
    rows = []
    output = output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    cli = [kicad_cli] if kicad_cli else [
        "flatpak", "run", "--command=kicad-cli", f"--filesystem={output}", "org.kicad.KiCad"]
    # Flatpak uses a private /tmp.
    with tempfile.TemporaryDirectory(dir=output) as temporary:
        for board in BOARDS:
            schematic = ROOT / "projects" / board / f"{board}.kicad_sch"
            exported = Path(temporary) / f"{board}.csv"
            subprocess.run([*cli, "sch", "export", "bom", "--preset", "OBC purchasing",
                            "--format-preset", "CSV", "--output", str(exported), str(schematic)],
                           check=True)
            with exported.open(encoding="utf-8-sig", newline="") as stream:
                rows.extend(dict(row, Board=board) for row in csv.DictReader(stream))
            shutil.copyfile(exported, output / exported.name)
            if schematics:
                subprocess.run([*cli, "sch", "export", "pdf", "--no-background-color",
                                "--output", str(output / f"{board}.pdf"), str(schematic)], check=True)
    return rows


def read_overrides(path):
    changes = {}
    with path.open(encoding="utf-8-sig", newline="") as stream:
        reader = csv.DictReader(stream)
        fields = reader.fieldnames or []
        key = "Manufacturer Part Number" if "Manufacturer Part Number" in fields else "MPN"
        if not {key, "Spares", "Supplier"}.issubset(fields) or len(set(fields)) != len(fields):
            raise ValueError("Expected CSV columns MPN,Spares,Supplier")
        for row in reader:
            if None in row or None in row.values():
                raise ValueError(f"Wrong column count on line {reader.line_num}")
            mpn, spares, supplier = (row[k].strip() for k in (key, "Spares", "Supplier"))
            if supplier == "Unassigned" and "References" in row:
                supplier = ""
                if not mpn and not int(spares or 0):
                    continue
            if not mpn or mpn in changes or int(spares or 0) < 0:
                raise ValueError(f"Invalid or duplicate override on line {reader.line_num}")
            changes[mpn] = (int(spares or 0), supplier)
    return changes


def order_lines(rows, count, prefer, overrides=None):
    changes = read_overrides(overrides) if overrides else {}
    lines, seen = [], set()
    for group, quantity in part_groups(rows):
        part = group[0]
        mpn = part["MPN"]
        if mpn and mpn in seen:
            raise ValueError(f"Ambiguous MPN across manufacturers: {mpn}")
        seen.add(mpn)
        spares, supplier = changes.pop(mpn, (0, ""))
        available = [s for s in SUPPLIERS if any(r.get(s, "").startswith("https://") for r in group)]
        if supplier and supplier not in available:
            raise ValueError(f"No {supplier} link for {mpn}")
        if not supplier and available and mpn:
            supplier = prefer if prefer in available else available[0]
        required = count * quantity
        buy = required + spares
        price = unit_price(part["Price breaks EUR"], buy) if mpn else None
        lines.append({
            "Manufacturer": part["Manufacturer"], "Manufacturer Part Number": mpn,
            "References": " / ".join(f"{r['Board']} {r['Reference']}" for r in group),
            "Value": part["Value"], "Required": required, "Spares": spares, "Quantity": buy,
            "Supplier": supplier or "Unassigned", "Linked suppliers": " / ".join(available),
            "Recorded EUR": f"{buy * price:.2f}" if price is not None else "",
            "Product link": next((r[supplier] for r in group if r.get(supplier)), ""),
            "Price source": part["Price source"], "Price checked": part["Price checked"],
            "Sourcing notes": " ".join(dict.fromkeys(r.get("Sourcing notes", "") for r in group)),
        })
    if changes:
        raise ValueError(f"Unknown MPNs: {', '.join(changes)}")
    return lines


def write_order(lines, output):
    output.mkdir(parents=True, exist_ok=True)
    write_csv(output / "review.csv", lines)
    columns = ["Manufacturer Part Number", "Quantity"]
    named = [line for line in lines if line["Manufacturer Part Number"]]
    write_csv(output / "quote-all.csv", named, columns)
    for supplier in SUPPLIERS:
        selected = [line for line in lines if line["Supplier"] == supplier]
        write_csv(output / f"{supplier}.csv", selected, columns)
        print(f"{supplier}: {len(selected)} lines")
    missing = [line["References"] for line in lines if line["Supplier"] == "Unassigned"]
    if missing:
        print("Excluded from both supplier lists:", ", ".join(missing))
    costs = [Decimal(line["Recorded EUR"]) for line in lines if line["Recorded EUR"]]
    print(f"Recorded-price subtotal with spares: €{sum(costs):,.2f} ({len(lines) - len(costs)} unpriced)")
    print(f"Review matches, quantities and live quotes before ordering: {output / 'review.csv'}")


def export(output, kicad_cli=KICAD_CLI, schematics=False, order=None, prefer="Mouser", overrides=None):
    rows = export_boards(output, kicad_cli, schematics)
    with (ROOT / "offboard.csv").open(encoding="utf-8-sig", newline="") as stream:
        rows.extend(csv.DictReader(stream))
    cost_rows(rows)
    if order:
        write_order(order_lines(rows, order, prefer, overrides), output / f"order-{order}")
    return write_report(rows, output, schematics)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT.parent / "target" / "bom")
    parser.add_argument("--kicad-cli", default=KICAD_CLI)
    parser.add_argument("--schematics", action="store_true", help="Also export all schematic sheets as PDFs")
    parser.add_argument("--order", type=int, metavar="N", help="Prepare supplier CSVs for N devices")
    parser.add_argument("--prefer", choices=SUPPLIERS, help="First choice when both suppliers are linked")
    parser.add_argument("--overrides", type=Path, help="Edited copy of review.csv or CSV with MPN,Spares,Supplier")
    args = parser.parse_args()
    if args.order is None and (args.prefer or args.overrides):
        parser.error("--prefer and --overrides require --order")
    if args.order is not None and args.order < 1:
        parser.error("--order requires a positive device count")
    try:
        export(args.output, args.kicad_cli, args.schematics, args.order, args.prefer or "Mouser", args.overrides)
    except ValueError as error:
        parser.error(str(error))
    print(f"BOM: {args.output.resolve() / 'index.html'}")


if __name__ == "__main__":
    main()
