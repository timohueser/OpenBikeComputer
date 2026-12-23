# Hardware

The electronics of the device, as KiCad 10 projects: schematics, layouts, the project symbol and
footprint library and the 3-D models. `bom.py` makes the parts list with prices. The owner
does the design of the main board by hand. An agent changes a board only when its issue says so,
and the owner examines pictures of the result before the merge.

The firmware pin map is not here. It is in `firmware/obc-fw-nrf54l/src/board.rs`, and it follows
the nRF54LM20 development kit, not the main board. The pins must be ported before the firmware
runs on `OBC_PCB`; the [main board README](projects/OBC_PCB/README.md) has the GPIO map of the
board. The enclosure is designed in Fusion, outside the repository; `enclosure/export/` holds an
export of the device model.

## Where to start

| Path | What |
| --- | --- |
| `projects/OBC_PCB/` | The main board. Its [README](projects/OBC_PCB/README.md) has the ERC and DRC commands, the GPIO map and the bring-up rules. It uses `shared/power_management.kicad_sch`. |
| `projects/USB_Baseboard/` | The USB board. It is in the parts list. |
| `projects/USB_Flex/` | The USB flex cable. It is not in the parts list. |
| `projects/OBC_Fit_Test/` | A fit-test schematic with no layout. |
| `libraries/` | `obc.kicad_sym`, `obc.pretty/` and `3dmodels/` ([README](libraries/3dmodels/README.md): units, origin, source of each model). |
| `bom.py` | Combines both board exports with the separately purchased parts in `offboard.csv`. |
| `rf/` | Field simulations of antennas: the main board, and a reference case for each of its two antennas. See [Simulate the antennas](#simulate-the-antennas). |
| `enclosure/export/` | The device model out of Fusion: housing, display, battery, mount and USB flex as STEP and STL. Its [README](enclosure/export/README.md) has the coordinate system and the open points. Fusion is the master; nobody edits the files. |

`OBC_PCB`, `USB_Baseboard` and `USB_Flex` each hold a PDF of their schematic, named after the
project, for readers without KiCad; after a schematic change, re-export it with
`kicad-cli sch export pdf --no-background-color`.

## Edit the parts data

Open the `.kicad_pro` of `OBC_PCB` or `USB_Baseboard` in KiCad 10. In the Schematic Editor, open
**Edit Symbol Fields** and select **OBC specifications**. Edit ratings, part numbers, supplier
links and prices there. The fields are hidden on the drawing to keep it readable. Edit board
parts in the schematics and the Sharp panel in `offboard.csv`. Each quantity is per device.

| Field | Format |
| --- | --- |
| Manufacturer / MPN | Exact manufacturer and order code; the same spelling on each instance |
| Mouser / DigiKey | Product page for that order code |
| Alternate MPN / Alternate source | Separate order code, such as another reel size |
| Price source | Supplier page used for the recorded prices |
| Price breaks EUR | Quantity and EUR per part, excluding VAT: `1:0.12;10:0.08;1000:0.04` |
| Price breaks EUR, whole reels | Add an order multiple: `1000@1000:0.03` |
| Price checked | ISO date when the supplier prices were checked |
| Selection notes | Electrical or mechanical checks still required |
| Sourcing notes | Stock, delivery, packaging or quote limits |

For one board's CSV in KiCad, open **Generate Bill of Materials**, select **OBC purchasing** and
the **CSV** format. The preset excludes DNP parts and symbols marked **Exclude from bill of
materials**. It includes shield lids: board exclusion and BOM exclusion are separate flags.

## Run and test

```sh
python3 hardware/bom.py            # writes target/bom/index.html, purchasing.csv and the board CSVs
python3 hardware/bom.py --schematics   # also one PDF per board with all sheets
python3 hardware/bom.py --order 3      # prepare local supplier lists for three devices
python3 -m unittest tools.tests.test_hardware_bom
python3 -m unittest tools.tests.test_enclosure_export   # the manifest of enclosure/export/ against its files
```

`bom.py` uses the Python standard library and KiCad 10's `kicad-cli` from PATH, the macOS
application or Flatpak. `--kicad-cli PATH` and `--output PATH` override the defaults. The tests mock
`kicad-cli`, so they run without KiCad. No `obc` task covers hardware, and no CI job runs ERC
or DRC: run them by hand from the main board README.

The exports stay local: the site publishes no BOM or schematics.

## Simulate the antennas

`rf/` holds antenna models in Python for openEMS, an open field solver. No distribution
packages openEMS, so `rf/Containerfile` builds it from its release sources, and `rf/run` runs
one model inside that container with podman and a cap on memory and cores (`OBC_RF_MEM`,
`OBC_RF_CPUS`). A run ends when the energy has fallen by 40 dB, or by `OBC_RF_END_DB`.
The first call builds the container. Each run prints what it cost and writes a chart and a JSON
file to `target/rf/`. The solver is bound by memory traffic: runs in parallel share it, so queue
them one at a time. No CI job has a field solver. The manual suite `hardware.rf-reference` owns
`rf/`: after a change, run its quick reference case and read the chart.

```sh
hardware/rf/run ti_ifa.py                          # TI's 2.4 GHz copper antenna on TI's own board
hardware/rf/run taoglas_ggbla125.py                # the GNSS antenna on the test board of its data sheet
hardware/rf/run main_board.py --antenna bluetooth  # the main board, bare, with one of its antennas
hardware/rf/run main_board.py --antenna gnss
hardware/rf/run both_antennas.py --device all      # Bluetooth power that reaches the GNSS feed
hardware/rf/run gnss_copper.py                     # a GNSS antenna of plain copper on a plain board of our size
```

The TI and Taoglas reference cases compare tuning with published curves. Taoglas uses
a fitted black box at the chip pads. Select the test board with `--board-length` and
`--antenna-at`, reuse a saved board with `--reuse`, and fit the chip with `--fit`.

`main_board.py` reads the main board outline, slots, non-plated drills, F.Cu and In1
ground fills and the active antenna from KiCad through `board.py`. Refill before saving.
It models the ground as a block and four large components as metal boxes. It omits
the other radiator and the routed signals. The USB board and tab come from the Fusion
export. Check the folded flex, J3 and L102 against `device.py` after a board change.

`bluetooth_match.py` screens the antenna-side network from a saved Bluetooth run.
Supply the estimated 50 Ω line lengths from AE2 to C48/R35 and from R35 via J7 to C47.
It ranks by the lowest radiated power fraction at five frequencies. Repeat with the
routed lengths. Check the radio-side filter separately against Nordic's QGAA layout.

`obc exec python3 hardware/rf/layout_comparison.py` compares two gaps to the display supply
using the In5 stack and NumPy. It assumes parallel lines and ideal returns. Check the actual
route, vias, slots and shared supply impedance separately.

For GNSS, `main_board.py` feeds the printed ANT1 pad over In1. The model omits the feed
line, matching pad parasitics and receiver. Keep `GNSS_TUNING` in sync with L7, C27, C32
and C31. Compare the same fixed match across assemblies before looking at the retuned
result. Sky RHCP is the fraction of input power radiated with right-hand circular
polarization above a horizontal display, sampled at `radiated_hz`. Check the directional
pattern in `far` as well. Neither metric predicts receiver noise from the electronics.

`gnss_copper.py` studies the radiator on simplified ground shapes. It has
two layouts (`--layout corner`, `--layout long`), reports both bands without tuning parts, with
the best lossless ones and with the best ones of a real quality. `--usb-link` adds a rough
stand-in for the USB board under the antenna and measures its link to the main ground as a
second port. The wires of the flex, each with its part, are added by calculation, so `--reuse`
tries other wires without a field run: `--usb-link coil coil choke` is a coil in the power
wire, one in the ground wire and a choke on the data pair.

`--device` of both models puts the device around the board (`device.py`), from the bodies of the
Fusion export (`enclosure/export/`, a snapshot of the Fusion design).
`device.py` estimates electrical properties and connections. Use `--device none`
for the bare board on the device grid, `--device all` for the assembled device and
`--device all,housing=high` to try a higher housing permittivity.

Both antennas default to the S-fold at the lower left
(`path=corner`), a ground jumper at L102 (`link=metal`), and the provisional battery service
loop approximated by a single conductor (`battery=loop`). Use `battery=leads` for the straight harness.
H1 and H2 fasteners are absent from the export. The enclosure model assumes floating metal
fasteners on the display side, with 1.6 mm shafts and heads 4.4 mm across and 1 mm tall.
Compare `board_screws=off` and `board_screws=back` until the hardware is confirmed.
Use `cable=on` to include a long USB cable. In the copper study, `patch`
varies the optional metal over the socket and `link=port` allows `--usb-link` sweeps.
The board model takes its ground from the fills.

```sh
hardware/rf/run main_board.py --antenna bluetooth --device all
hardware/rf/run bluetooth_match.py main_board_bluetooth.json --feed-mm 2.5 --test-mm 7.5
hardware/rf/run main_board.py --antenna gnss --device all --out closed
hardware/rf/run main_board.py --antenna gnss --device all,cable=on --out plugged
hardware/rf/run main_board.py --antenna gnss --device all,mount=metal,hand=on --out mounted
```

- The cell size across an antenna decides the result. Run a new model at two cell sizes
  before you trust a frequency (`--fine` of `ti_ifa.py`). Fitted values belong to the grid
  they were fitted on.
- An efficiency is the share of the power sent to an antenna that leaves the model as
  radiation. The GNSS reference model measures it with `--radiated`, and its part is fitted on
  such runs; without, it gives what the board takes, which also counts the heat in the FR4.
- The multiport Taoglas fit amplifies power balance errors. Compare the radiated and
  port-based efficiencies on its test boards. The fit misses the shallow test board and
  applies only to the reference part.
- Draw only the copper that is there. A ground edge beside an antenna tip that is a fraction of
  a millimetre off, or a block of metal where one layer reaches the antenna, moves the tuning
  by several percent.
- A body thinner than a cell falls between the grid lines and is lost without a warning.
  `device.py` draws the cables, the wires and the display's metal layer as sheets and lines.
  Before you trust a new body, look at a slice of what the grid holds: sample
  `GetPropertyByCoordPriority` of the model's structure on its grid lines.
- A box that clears copper must rank below the antenna's copper and ports. A port under a
  higher-ranked material is gone, and the run still ends normally.
- An STL body that is not closed is left out without a warning. `device.py` welds the corners of
  each body and stops on one that is still open.
- A fit that reproduces a dip proves nothing. Test a stand-in for a part on a layout it was not
  fitted on before you use it there. When a new model surprises, first rebuild the reference
  through the new code path, then change one thing at a time.
- A connector drawn as a block of metal is a perfect ground. A cable that reaches ground through a
  track and a capacitor needs their inductance (`J6` in `device.py`): without it, the backlight is
  a resonator tuned to L1.
- Test a metal part near an antenna both loose and linked: a board that hangs under an antenna on
  one thin link is a resonator, and the link decides whether it matters.
- Search tuning parts with their loss in the search. Lossless parts flatter an antenna that is far
  off tune, and the best lossy set differs from the best lossless one.
- Do not rank on the radiated share of an antenna that takes only a few percent of the power: it
  is a small difference of large numbers.

## How prices are computed

The estimates cover 3, 10, 100 and 1,000 devices without spares, each with both boards and a display.
Price breaks use the combined MPN quantity across boards. Reel prices apply to whole reels.
Use the last eligible break for larger quantities. Missing prices give a known-price subtotal.
The report excludes bare PCBs, flex, battery, SD card, enclosure, assembly, shipping and VAT.

## Prepare an order

1. Run `python3 hardware/bom.py --order 3`. Open `target/bom/order-3/review.csv`.
   Check **Unassigned** first. Those parts are missing from both supplier lists.
   Mouser gets first choice when both suppliers are linked. `--prefer DigiKey` reverses it.
2. For changes, save a copy as `prototype.csv` outside the output folder. Keep part numbers
   as text. Edit only **Spares** (extra pieces for the entire order) and **Supplier**.
   Run `python3 hardware/bom.py --order 3 --overrides prototype.csv`. KiCad quantities
   and prices are recalculated. A short CSV with just `MPN,Spares,Supplier` also works.
3. Upload `Mouser.csv` to [Mouser](https://www.mouser.com/bom/) and `DigiKey.csv` to
   [DigiKey](https://www.digikey.com/en/mylists/). Map manufacturer part number and quantity.
   Use a multiplier of one. Check matches, stock, packaging, minimums and prices before checkout.
   J1 buys the connector. The DigiKey list includes the [panel](https://www.digikey.de/en/products/detail/sharp-microelectronics/LS021B7DD02/23347701) separately.

Recorded prices can come from the other supplier. Use `quote-all.csv` only to request
a single-supplier quote. It includes every selected MPN. The script uploads nothing.

## Gotchas

- Two prices for the same manufacturer and MPN stop the export, also across the two boards. Edit
  all instances of an MPN together. When you change an MPN, clear its price fields until you
  have a quote for the new part.
- A price needs a **Price source** and a **Price checked** date, or the export stops.
- `bom.py` selects the KiCad presets **OBC purchasing** and **OBC specifications** by name. Only
  the `.kicad_pro` files of `OBC_PCB` and `USB_Baseboard` define them. A renamed preset breaks
  the export.
- Library and 3-D model paths are relative to the project (`${KIPRJMOD}/../../libraries/...`).
  A moved project folder breaks them. Keep the library tables with the project files.
- The review notes (selection, sourcing, tuning, footprint status) are in `purchasing.csv` and
  not on the HTML page. A test holds this.
- `hardware/.gitignore` ignores `*.csv` and `*.xml`, so an export in the tree is not committed.
- Supplier prices change, and indexed supplier pages lag the live catalogue. Refresh prices and
  check stock before a purchase.
- The report does not qualify the design for production. Check capacitor DC bias and total rail
  capacitance before a release, and review RF tuning and provisional footprints in the notes.
- Check the contact numbers of a new footprint against the data sheet, not against a related
  footprint. Hirose numbers the FH34SRJ contacts from the right when the signal lands are above
  the hold-downs; the 12-contact footprint that J3 came from numbered them from the left. The
  WE-CNSW HF choke at FL101 has other lands than the standard WE-CNSW 0805.
- A rule area is a polygon. Its bounding box can hold parts that the area does not.
- The export scripts of `enclosure/export/` are not in the repository. A new import of a board
  STEP into the Fusion master breaks the pasted copies that point into the old import.

## Scripting KiCad

- After `board.Remove(item)`, `GetTracks()` and `GetDrawings()` of the same board fail. Collect
  the lists first.
- `pcbnew.SaveBoard(path, board)` without the third argument `True` writes default rules into the
  `.kicad_pro`.
- A via that touches no track takes the net of the copper it meets when the board loads again.
  Mark a stitching via with `SetIsFree(True)`.
- A zone fill in the session that changed the outline ignores the new edge: save, load, fill,
  save.

## Licence

CERN-OHL-S-2.0 (`LICENSE`); `libraries/` holds the licences of third-party models.
