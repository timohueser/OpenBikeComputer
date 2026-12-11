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
| `bom.py` | The combined parts list of the main board and the USB board. |
| `rf/` | Field simulations of antennas: the main board, and a reference case for each of its two antennas. See [Simulate the antennas](#simulate-the-antennas). |
| `enclosure/export/` | The device model out of Fusion: housing, display, battery and mount as STEP and STL. Its [README](enclosure/export/README.md) has the coordinate system and the open points. Fusion is the master; nobody edits the files. |

`OBC_PCB`, `USB_Baseboard` and `USB_Flex` each hold a PDF of their schematic, named after the
project, for readers without KiCad; after a schematic change, re-export it with
`kicad-cli sch export pdf --no-background-color`.

## Edit the parts data

Open the `.kicad_pro` of `OBC_PCB` or `USB_Baseboard` in KiCad 10. In the Schematic Editor, open
**Edit Symbol Fields** and select **OBC specifications**. Edit ratings, part numbers, supplier
links and prices there. The fields are hidden on the drawing to keep it readable. The schematic
fields are the source of truth; every exported file is generated.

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
python3 -m unittest tools.tests.test_hardware_bom
python3 docs/build_docs.py --hardware --check-links   # the site page, as published
```

`bom.py` uses the Python standard library and KiCad 10's `kicad-cli`, from PATH or the macOS
application; `--kicad-cli PATH` and `--output PATH` override the defaults. The tests mock
`kicad-cli`, so they run without KiCad. No `obc` task covers hardware, and no CI job runs ERC
or DRC: run them by hand from the main board README.

The site publishes the report, the CSV files and the schematic PDFs from `develop`. A change
under `hardware/` starts the site build, which installs KiCad and sets `OBC_BUILD_HARDWARE=1`.
See [docs/README.md](../docs/README.md#run-and-test) for the preview.

## Simulate the antennas

`rf/` holds antenna models in Python for openEMS, an open field solver. No distribution
packages openEMS, so `rf/Containerfile` builds it from its release sources, and `rf/run` runs
one model inside that container with a cap on memory and cores (`OBC_RF_MEM`, `OBC_RF_CPUS`).
A run ends when the energy has fallen by 40 dB, or by `OBC_RF_END_DB`.
The first call builds the container. Each run prints what it cost and writes a chart and a JSON
file to `target/rf/`.

```sh
hardware/rf/run ti_ifa.py                          # TI's 2.4 GHz copper antenna on TI's own board
hardware/rf/run taoglas_ggbla125.py                # the GNSS antenna on the test board of its data sheet
hardware/rf/run main_board.py --antenna bluetooth  # the main board, bare, with one of its antennas
hardware/rf/run main_board.py --antenna gnss
hardware/rf/run gnss_copper.py                     # a GNSS antenna of plain copper on a plain board of our size
```

The first two models are reference cases: each compares the simulated tuning curve with the
published one. The inside of the GNSS antenna is not public. Its model simulates the board with
a port in each place where the part touches it, and adds the part afterwards by calculation, as
a fitted black box between its pads. `--board-length` and `--antenna-at` pick one of the data
sheet's test boards, `--reuse` tries the part on the saved board of an earlier run, and `--fit`
fits the part's values. A board with a part whose inside is unknown can be modelled the same
way.

`main_board.py` builds each antenna like its reference case, so that the two can be compared.
It reads the board through `board.py` from the KiCad file itself: the outline, the slots, the
copper fills as KiCad last filled them, the pads. It needs no KiCad and no export step, so a
saved change of the board is in the next run. Refill the zones in KiCad before you save.

`gnss_copper.py` is a study, not the board's antenna: a GNSS antenna that is one copper trace
on a plain board of the main board's size, held inside the outline of the real board. It has
two layouts (`--layout corner`, `--layout long`), reports both bands without tuning parts, with
the best lossless ones and with the best ones of a real quality. `--usb-link` adds a rough
stand-in for the USB board under the antenna and measures its link to the main ground as a
second port. The wires of the flex, each with its part, are added by calculation, so `--reuse`
tries other wires without a field run: `--usb-link coil coil choke` is a coil in the power
wire, one in the ground wire and a choke on the data pair.

`--device` of both models puts the device around the board (`device.py`), from the bodies of the
Fusion export (a snapshot of the Fusion design, on its own branch until it is on `develop`). The
export sets no material, so `device.py` says what each body is made of and what it is tied to, and
gives each unknown a range: `--device none` is the bare board on the grid of the device, `--device
all` the device with its defaults, `--device all,housing=high` one end of one range. In the device
the copper antenna's board has the real outline, with J3 on the back as the board places it. `link`
says how the USB board's flex joins the main board at J3: through the coils and the choke that the
long layout needs, by plain wires as drawn, not at all, or through a second port, so that
`--usb-link` tries any wires by calculation. `cable=on` plugs a long USB cable into the socket. The
flex lies on the battery a tenth of a millimetre over its foil; the grid holds it a cell higher,
over a filler of the same capacitance. `flex=spaced` holds it a millimetre over the foil on a
foam spacer, `flex=off` leaves it out, and `path=left` takes it from the USB board's left end
north, left of the antenna's ground leg. `path=corner` puts J3 in the board's lower left corner
and folds a straight flex in an S from a tab of the USB board up into it, beside the battery;
its ground reaches the main ground as the board draws it, through a track 0.1 mm under the plane
In6 and a 0 Ω part.

```sh
hardware/rf/run main_board.py --antenna bluetooth --device all
```

- The cell size across an antenna decides the result. Run a new model at two cell sizes
  before you trust a frequency (`--fine` of `ti_ifa.py`). Fitted values belong to the grid
  they were fitted on.
- An efficiency is the share of the power sent to an antenna that leaves the model as
  radiation. The GNSS reference model measures it with `--radiated`, and its part is fitted on
  such runs; without, it gives what the board takes, which also counts the heat in the FR4.
- A part added by calculation multiplies the solver's error. Between the GNSS part and the
  board run waves that carry many times the power going in at the feed, and the solver's
  balance of power is off by about a hundredth of what they carry. The GNSS models print each
  efficiency with that error and with the figure by the ports; where the two figures disagree
  by more than the FR4 can lose, neither is a result. The error grows as the board gets
  shorter. An antenna with one port, as the Bluetooth one, has no such waves.
- The GNSS part is a black box fitted to the data sheet's mid-edge and corner boards. It
  follows a board it has not seen only when the copper next to the part copies one of those
  layouts; it misses the data sheet's third layout (`--antenna-at shallow`). The main board's
  layout next to the part is its own: read no GNSS number off it.
- Draw only the copper that is there. A ground edge beside an antenna tip that is a fraction of
  a millimetre off, or a block of metal where one layer reaches the antenna, moves the tuning
  by several percent.
- A body thinner than a cell falls between the grid lines and is lost without a warning.
  `device.py` draws the cables, the wires and the display's metal layer as sheets and lines.
  Before you trust a new body, look at a slice of what the grid holds: sample
  `GetPropertyByCoordPriority` of the model's structure on its grid lines.
- A box that clears copper must rank below the antenna's copper and ports. A port under a
  higher-ranked material is gone, and the run still ends normally.

## How prices are computed

The two build sizes are 10 and 1,000 devices. Each device has one main board and one USB board.

- A price break uses the total quantity of a part number over both boards, because one purchase
  buys the total.
- A reel price applies only when that quantity is a multiple of the reel size.
- Where no higher break exists, the last eligible break gives a conservative estimate.
- A part with no price stays blank. The sum is then a "known-price subtotal", never a total.
- The report covers schematic components. It leaves out bare PCBs, the USB flex, the display,
  the battery, the SD card, the enclosure, assembly, shipping and VAT.

`tools/tests/test_hardware_bom.py` holds these rules.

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

The licence is CERN-OHL-S-2.0 (`LICENSE`); `libraries/` holds the licences of third-party models.
