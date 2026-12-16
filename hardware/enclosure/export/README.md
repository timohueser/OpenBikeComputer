# Device model exported from Fusion

**Fusion is the mechanical master.** This is **OpenBikeComputer / The Real Thing**, version
**35** with unsaved changes, at timeline marker **358 of 362** in Fusion 2707.1.23. The file
ID is in [manifest.json](manifest.json). Opening saved v35 alone may give a different model.
Change the source designs and re-export to change this folder.

The board comparison uses Git `98547ae90a5ac1f96d0419ca21f9cc7af6ef0915`, with hardware
through `c1ca6046c89fb9c1d1ca6445e9d14479e41b6bde`. The current Fusion main-board occurrence
is labelled `OBC_PCB - KiCad c1ca6046c8:1`. The printed GNSS antenna **ANT1 is present**.
Use the KiCad projects for the board copper, component population and flex artwork.

**Open fit issues.** The pouch and wrap penetrate the floor, all eight housing screw heads
interfere, the USB fold just clips the wall, and the battery harness ends short of the
protection board. The main-board fasteners, sensor vent path, seal compression and display
metallization still need confirmation. The export preserves these conditions.

## Files and selection

| File | Contents |
| --- | --- |
| [assembly.step](assembly.step) | 109 named solids in assembly coordinates. The only populated board component included is main-board J3. |
| [bodies/](bodies/) | One closed binary STL per solid, in millimetres. Filenames and solid names are the interface with [the RF model](../../rf/device.py). |
| [manifest.json](manifest.json) | Source state, transforms, body names, Fusion paths, classes, bounds, volumes, triangle counts and exclusions. |
| [views/](views/) | Six orthographic views, an [overview](views/07_overview_from_plus_x_minus_y_plus_z.png), two exploded views, four antenna sections and a [height map](views/14_free_height_over_board_faces.png). |

The assembly uses the fitted occurrences even when hidden. The 61 false values of
`visible_in_fusion` record visibility during export. The source stayed open and modified.
A separate untitled document received world-coordinate copies and the simple shapes below.
It produced the STEP and meshes and was closed without saving. The views use the meshes,
with the clear window indicated by the underside face boundary. The sections add KiCad
part boxes and the printed antenna shapes. Exploded groups move along Z with cables frozen
in their assembled shape.

- **78 direct bodies** include both housings, both gaskets, buttons and springs, the pane,
  display and cradle, cell, protection board, wrap, harness and plug, main laminate, ten J3
  bodies, folded flex and stiffener.
- **29 simple shapes** replace maker or unattributed models. Ten screws have Ø3 heads and
  Ø1.6 shanks. Ten inserts are Ø2.5 × 2.5 tubes with Ø1.6 bores. Four button O-rings are
  tori. Four open clips are represented by trimmed closed rings. The mount is a Ø23.8
  cylinder relieved against the housing. The original bayonet reaches 28.2 across its
  tabs and has two Ø3.2 holes. Neither tabs nor holes are in the proxy.
- **Two derived bodies** split the one USB laminate at x = −14.0 into `usb_board_bare`
  and `usb_board_tab`. Their volumes sum to 197.610 mm³.
- Exclusions include the FDM frame `Cover Glass:1 / Body1`, mould tools, old blocks,
  duplicate socket, flex studies, all board copper and other populated models. Keep the
  independently drawn J3. The supplier models used for fit checks stay outside this export.

`Sketch2`, `Extrude2`, `OBC_Screen` and the screenshot canvas lie beyond the marker.
Two captured positions for J3 have lost their component positions. A pasted ACHR-02V-S
plug has lost its source context. These three timeline warnings remain. Check the actual
placements before relying on a recompute.

The solid `Cover glass - underside print` is assigned **Glass**. Its black print is a face
appearance, with no separate thickness. Default Steel on other selected bodies gives no
evidence of composition. The manifest leaves their material unknown. Classes and colours
identify roles. They do not determine dielectric properties or electrical connections.

## Registration and checks

Millimetres in Fusion world coordinates. The origin in plan is KiCad (100, 100).
**x = KiCad x − 100**, **y = 100 − KiCad y**. The top of the display is +y, the USB end
is −y, the display faces +z and the mount faces −z. The case with buttons and mount spans
x ±27.5, y about ±38.5 and z −21.5 … 2.0.

Use KiCad 10.0.4 with `kicad-cli pcb export step --subst-models --no-dnp --user-origin 100x100mm`
on each project. Translate the resulting STEP in millimetres without rotating it.

| Project | Translation (x, y, z) | Laminate in assembly |
| --- | --- | --- |
| [OBC_PCB](../../projects/OBC_PCB/) | (0, 0, −5.3536) | x ±21.10, y ±33.60 at the widest points. Back −5.3536, front −3.8500. Volume 3226.895 mm³. |
| [USB_Baseboard](../../projects/USB_Baseboard/) | (0, +0.000398, −11.59539) | x −14 … 10, y −33.700 … −24.950 plus tab to x −18.1 and y −27.700. Top −10.48539, thickness 1.110. |
| [USB_Flex](../../projects/USB_Flex/) | Flat XY registration at the tab | Fold about X to reach J3. No rigid transform fits both ends. The STEP core alone is 0.025 thick. |

The populated STEP comparison uses world-axis bounding boxes grouped by occurrence.
All 147 main and six USB component models and both laminates agree within 0.001 mm except
J1. Its Fusion y range is −7.924 … −5.074 and the KiCad model spans −7.974 … −4.924.
The footprint centre agrees. C47, C48 and C50 are DNP. Printed antennas, solder landings
and test pads are checked as artwork where relevant. Placement agreement alone gives
no assurance of routing, solderability or tolerance.

The STEP re-import yields 109 valid solids. Fusion reports the manifest volumes.
Each STL uses 0.005 mm surface tolerance. Unchanged meshes are retained after comparison
with the fresh export. Mesh bounds agree with the solids within 0.01 mm and volumes within
3.5%, with the largest differences on thin curved bodies. Every mesh remains closed when
vertices are rounded to 0.001 mm as in the RF reader.

## Fit in the assembled position

Distances below are nearest 3D separations in mm between nominal solids unless marked
otherwise. The populated checks use the fresh KiCad models. The antenna checks extrude
the front copper polygons and pads by 0.035 mm. Volumes are common solid in mm³.
Contacts inside drawing models and uncompressed seals are listed separately from hard
interferences. No manufacturing allowances or deformation are applied.

### Case, board supports and buttons

| Interface | Result |
| --- | --- |
| Pouch / bottom housing | **0.328 penetration**, about 428.23 mm³. Floor z −13.50, cell bottom −13.828. |
| Kapton / bottom housing | **0.310 penetration**, 12.52 mm³. The wrap also overlaps the pouch by 25.70 mm³. |
| Eight housing screws / bottom housing | **0.50 penetration** at every head, z −13.5 … −13.0. About 1.58 mm³ each with the Fusion screws, 1.63 with the simple heads. Check head seats and counterbore depth. |
| Housing gasket | Uncompressed model overlaps the upper and lower housings by 229.36 and 9.49 mm³, and each upper insert by 0.17 mm³. Required compression and closing force are unknown. |
| Main laminate | 0.0464 to lower supports, 0.050 to cradle feet and 0.450 to top housing. Front fills pass under feet. Nominal 0.035 copper plus 0.020 mask can consume the whole front gap. Verify the finished stack and clamping. |
| SH1 / cradle | 0.250. R40 has 0.350, C51 has 0.405 and U4 has 0.505 to the cradle. Both shield cans clear the reflector by 0.463. |
| Switches | About 1.21 from button tips to switch models. Verify travel. O-rings, springs and clips overlap adjacent solids by up to 0.21 mm³ per pair in Fusion. Closed clip proxies overlap the shafts by 0.49 mm³. |

The housing screws and inserts lie near (±12, ±34.5) and (±22, ±20.5). The USB screws
are at (±8, −26.95). Their heads sit 0.085 above the USB laminate and clear the socket by
1.50. Small screw/insert intersections in the source represent thread engagement.

**H1 and H2.** Both Ø1.8 holes at x ≈ ±18.05721, y −30.70096 align with Ø3.2 bores in
the lower bosses, z −9.4 … −5.4. KiCad reserves both heads. Fusion has neither screws nor
inserts there. With the RF assumption of a Ø1.6 shaft and Ø4.4 × 1.0 head on the display
side, the shaft has 0.10 radial clearance and H2's head clears ANT1 by 0.542. A head
placed against the back copper intersects each boss by about 7.08 mm³. The rear-head RF
case needs a different mechanical seat.

The quarter-turn mount touches the lower housing at z −16.5 without solid interference.
There is no attachment hardware, assigned metal, bike-side holder or handlebar in the assembly.

### USB socket, flex and J3

[Longitudinal section](views/10_cut_gnss_area_along_board_plane_x-15.3.png) through the
corner fold. **J3 on the main board** is the Hirose FH34SRJ-6S-0.5SH drawing model.
**J3 on the daughterboard** is the USB socket. The latter's shell spans x ±5.0,
y −33.699 … −25.944 and z −10.950 … −5.740. The full model extends to y −34.299.

- The socket clears the main laminate by 0.387 and lower housing by 0.100. The USB seal
  is effectively in contact with socket and housing (0.0004 gaps). USB U8 has 0.110,
  R101/R102 0.200, D1 0.390 and C1 0.520 to the lower housing. The USB laminate is
  0.0046 from its lower seats and inserts. Check actual copper, solder and seal preload.
- Main J3 at (−15.31, −23.79) opens to −y. Its housing spans x −17.81 … −12.81,
  y −25.69 … −22.79 and z −6.439 … −5.479. It clears the lower housing by 0.666.
  L101 and L102 are 1.04 from the actuator. Both hold-downs connect to board ground.
- Flex J1 and USB-board J1 share four lands centred at y −26.525. In increasing x,
  −16.66, −15.76, −14.86, −13.96, the nets are GND, D−, D+, VBUS (pads 4 through 1).
  B.Cu faces the tab. Flex J2 presents F.Cu to main J3. Six contacts at x −16.56 …
  −14.06 on 0.50 pitch line up in order GND, GND, D−, D+, VBUS, VBUS. Flex ground
  reaches board ground through L102. The tab interface omits solder thickness.
- The 3.50-wide tail enters 2.30 to y −23.39. The 0.11 flex plus 0.19 stiffener on
  −z gives 0.30 at the tip. Stiffener length is about 2.52. The y-z section at x −15.31
  gives about 17.08 along the folded strip versus 17.05 flat. KiCad calls for nominal
  R1.1 bends and 13.5 free length. Confirm insertion, bend strain and stack with the
  supplier. The listed core, copper and cover layers sum to 0.104 before finish.
- The fold spans y −27.950 … −22.625. It **clips the housing** by 0.0036 mm³ near
  x −17.06, y −27.95, z −7.61 … −6.78. It passes the wrap at **0.025**, the pouch at
  3.209 and the nearer battery wire at 9.045. The stiffener clears the actuator by
  only 0.010. The flex and stiffener enter the simplified J3 housing by 0.230 and
  0.267 mm³ and intersect all six contact models. This represents insertion and
  leaves actual spring travel and contact pressure unverified.

### Display and test access

| Layer from the display side | z range | Notes |
| --- | --- | --- |
| `cover_glass_full` | 0.800 … 2.000 | Single 46.6 × 58.067 pane flush with the housing. Clear window 34.4 × 45.867. No adhesive solid. |
| Air | 0.300 … 0.800 | The pane clears the cradle by 0.100. |
| Front polarizer | 0.048 … 0.300 | Border and active area are one layer. Active x ±16.2, y −14.833 … 28.367. |
| Colour filter and TFT glass | −0.352 … 0.048 | Interface −0.152. TFT x ±17.7, y −18.733 … 29.867. |
| Rear polarizer | −0.610 … −0.352 | Panel on four provisional edge seats. |
| Air | −0.710 … −0.610 | Nominal gap to diffuser. |
| Diffuser, light guide, reflector | −1.152 … −0.710 | Boundaries −0.800 and −1.072. Reflector x ±16.9, y −16.833 … 28.917. |
| LED strip | −1.252 … −1.152 | y −17.933 … −16.833, four illustrative LEDs. |

The Sharp LS021B7DD02 panel and assumed backlight have no explicit metal frame,
electrode or reflector foil solids. Conductive layers, their extent and grounding remain
uncertain. The one-piece cradle passes through four slots. What applies preload is open.

The LCD tail clears the laminate by 0.391 and the cradle by 1.775. Its overlap with the
KiCad J1 body is 0.418 mm³, plus 0.016 for the stiffener, representing insertion.
The backlight tail has 0.096 to the laminate, 0.080 to the cradle and 0.056 to the
modelled J6 pad tops. It overlaps the LED strip by 0.372 mm³. The provisional solder
end extends from y −9.97 to −6.97 over pads spanning −9.70 … −6.70.

**J8** is a bare three-pad coax landing at (−13.35, −20.10). The northern ground pad
has 0.30 lateral clearance to the cradle foot. The lip projects 0.15 over that pad at
z −2.56, leaving **1.25 vertical** from the KiCad STEP pad top. Above the signal pad
and southern ground pad there is 3.81 to the housing. R40 is close to the foot.
Check the solder fillet, lead exit and bend in the closed case with R40 removed.
No coax is fitted in the export.

### Cell, wiring and pressure sensor

The LP453048 pouch is 30.5 × 50.0 × 4.9 at x −15.46 … 15.04, y −19.84 … 30.16,
z −13.828 … −8.928. The back laminate is 3.574 above the cell. U1 has 1.023 to the
pouch with the provisional model and 0.789 with the 9.8 × 10.7 × 2.7 maximum envelope.
J2 has 1.559 and BZ1 has 1.389. Moving the battery to clear the floor consumes these gaps.

The protection board spans x ±15, y −24 … −20.4, z −12.15 … −11.35. The cell and
solder tabs overlap the pouch, board and protection packages in the simplified stack,
up to 0.40 mm³ per pair. Verify the physical tab routing.

The two provisional Ø0.63 AWG28 wires form a loop extending to x 13.315, y −3.179.
They clear the pouch by only 0.058 and graze the wrap. R24 clears the black lead by
0.698 and SW4 by 1.029. The wires meet the plug housing at J4 (7.25, −15.4). The
plug housing is 0.0014 from J4, with a 0.051 gap at each simplified contact.
**Neither lead reaches the protection board.** Their ends near x −4.2 and −3.2,
y −22.6 stop 1.418 above it. P− is at x 10.6 … 13.8 and P+ at −13.8 … −10.6.
The electrical return and final loop area cannot be inferred from these wires.

U5 (BMP581) is on the back at (−12.75, 14.5), 2.689 from the pouch and 4.508 from
the lower housing. The pouch and a continuous floor are directly below the package.
No dedicated exterior pressure path is apparent there. Confirm venting and sealing.

## RF interpretation

- [ANT1 section](views/11_cut_gnss_area_across_board_plane_y-26.5.png). The printed
  L1/L5 inverted-F polygon spans x −11.8 … 15.7, y −29.3 … −21.2. The feed is at
  (−8.3, −21.3), the Ø0.30 short at (−11.3, −21.1). Fusion and KiCad agree on its
  bounds and drill. Copper to main J3 is 1.910, top housing 2.050, cradle 2.277,
  socket 2.558, folded flex 2.626, USB screw heads 4.950 and pouch 5.604.
- [AE2 along Y](views/12_cut_bluetooth_along_board_plane_x0.15.png) and
  [across X](views/13_cut_bluetooth_across_board_plane_y28.7.png). The printed Bluetooth
  polygon spans x −7.05 … 7.35, y 26.0 … 31.4. The 0.35 gap between the SH1 and AE2
  **boxes** becomes 0.502 from copper to the SH1 solid. Other distances are 1.255 to
  the cradle, 2.663 to the assumed reflector, 2.701 to J2 and 5.078 to the pouch.
- [main_board.py](../../rf/main_board.py) reads KiCad copper. Its shield blocks use
  16.5-wide fabrication outlines. The STEP cans span x ±8.45, y 8.75 … 25.65 and
  −12.55 … 4.35, reaching z −1.615. The RF blocks reach −1.70. J8 and the future
  feed line are outside the GNSS reference model.
- [device.py](../../rf/device.py) uses the corner S-fold for GNSS. The USB board has
  routing, while the RF ground case treats it as solid metal. The rectangular tab
  approximation stops at y −27.3. The physical tab extends to −27.7. The loop model
  closes the missing PCM connection. Display metallization, reflector foil, H1/H2
  hardware and the bike holder are simulation choices. The foil approximation begins at
  y −16.2. Confirm those assumptions before interpreting a tuning change.
