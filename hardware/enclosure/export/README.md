# Device model, exported from Fusion

**Fusion is the master.** This folder is an export of the Autodesk Fusion design **"The Real
Thing"** (project OpenBikeComputer), **version 34**, as it was open on the owner's machine: with
unsaved changes on top of version 34, and with the timeline marker at item 353 of 357. Nobody
edits these files. To change the device, change the Fusion design and export again.

The export is the input of the radio simulation of the main board: the housing, the display, the
battery, the mount and the USB flex around the two antennas. The boards come from KiCad
(`hardware/projects/OBC_PCB`, `hardware/projects/USB_Baseboard`). Of their parts the export holds
one: J3, the connector of the USB flex on the main board.

| File | What |
| --- | --- |
| `assembly.step` | The whole device, 109 solid bodies, in millimetres. Each solid has the `name` of its entry in `manifest.json`; the components keep the names of the Fusion components. |
| `bodies/` | Each body as a binary STL in millimetres, in the coordinates of the assembly. |
| `manifest.json` | The source design, the coordinate system, one entry per body, and the groups of bodies that were left out. |
| `views/` | 14 pictures: six standard views, an overview, two exploded views, two cuts through the GNSS antenna area, two through the Bluetooth antenna, and a map of the free height over the board. Each picture has its caption in the image. |

## How the export was made

- The export only read the Fusion design. Nothing in it was changed, hidden, shown or saved.
- The unsaved changes on top of version 34 are the two boards, placed anew from the KiCad
  projects, and the USB flex, built anew for the place of J3.
- The scripts that made the export are not in the repository. A third export should give them a
  home in `hardware/enclosure/`.
- A script copied the chosen bodies, in world coordinates, into a new untitled Fusion document.
  That document made `assembly.step` and the pictures of the views, and was closed without
  saving.
- The STL files come from Fusion's mesher with a surface tolerance of 0.005 mm. The boxes of the
  meshes equal the boxes of the solids within 0.01 mm. The volume of a mesh is up to 3.5 % under
  the solid on thin round parts (springs, wires). `volume_mm3` in the manifest is the exact
  volume of the solid.
- The cut pictures and the height map were drawn from the STL files. The dashed boxes in them are
  board parts, taken as boxes from the KiCad models that Fusion holds. The red frame is the
  Bluetooth antenna or the GNSS antenna area.
- The state is the one on screen: the four timeline items after the marker (`Sketch2`,
  `Extrude2`, `OBC_Screen` and a screenshot canvas) are rolled back in Fusion and are not in the
  export.

## Units and coordinate system

Millimetres. The axes are the axes of the Fusion design.

| | |
| --- | --- |
| Origin | The centre of the main board outline: KiCad (100, 100). |
| +x | KiCad +x. `x = KiCad x − 100`. |
| +y | KiCad −y. `y = 100 − KiCad y`. +y is the top edge of the board (KiCad y 66.40) and the top of the screen. The USB socket and the "OBC" mark of the housing are at −y. |
| +z | The sky, when the device lies on its mount: the display and the cover glass. The mount is at −z. |
| Board outline | x −21.10 … 21.10, y −33.60 … 33.60. |
| H1 | (−18.06, −30.70), KiCad (81.94, 130.70). Hole radius 0.90. |
| H2 | (18.06, −30.70), KiCad (118.06, 130.70). Hole radius 0.90. |
| Board front face | z = −3.850. This is the KiCad front: the processor, the shield cans and the Bluetooth antenna. It faces the display. |
| Board back face | z = −5.354. It faces the battery: the GNSS module, the SD card socket, the switches and J3. |
| Device | x −27.50 … 27.50, y −38.50 … 38.50, z −21.50 … 2.00. |

The two face heights are the faces of the board body, which is 1.504 mm thick: the laminate
without the outer copper. The copper adds 0.035 mm on each side. A KiCad STEP of the main board
(`kicad-cli pcb export step`) fits with `z = KiCad z − 5.354`; one of the USB board with
`z = KiCad z − 11.600`, x and y as above.

## What is in the export, and what is not

`manifest.json` gives each body's `shape`:

- **As in Fusion** (77 bodies): both housings, the four buttons and their springs, the housing
  gasket, the USB gasket, the display cradle, the display and backlight layers, the flat cables,
  the battery with its protection board, tape, wires and plug, the USB flex with its stiffener,
  the 10 bodies of J3, and the body of the main board.
- **Simple shape** (29 bodies): parts whose Fusion body is a maker's model or a model of unknown
  source. Each is a plain shape of the same outer size in the same place.
  - 8 housing screws and 2 USB board screws (McMaster-Carr models): two cylinders each, head
    3.0 mm and shank 1.6 mm in diameter.
  - 4 O-rings on the buttons (McMaster-Carr): a torus.
  - 4 retaining rings on the buttons (McMaster-Carr): a closed flat ring. The real part is an
    open clip.
  - 10 threaded inserts (`m1.6_short`, source not recorded): a tube, 2.5 mm in diameter and
    2.5 mm long, with a 1.6 mm bore.
  - The mount (`Garmin quarter turn bayonet v1`, an imported STEP of unknown source): a cylinder
    23.8 mm in diameter from z −21.5 to −16.5, cut back where it would enter the bottom housing.
    The two bayonet tabs, which reach a diameter of
    28.2 mm over the lowest 1.5 mm, and two 3.2 mm holes are left out.
- **Derived** (3 bodies):
  - `cover_glass_full`. The cover glass in Fusion is a printed test frame with a window of
    34.4 × 45.87 mm. The export fills the window: a full pane with the outline of the frame
    (46.6 × 58.07 mm, corners as in the frame), 1.2 mm thick, at z 0.80 … 2.00. This body does
    not exist in Fusion.
  - `usb_board_bare` and `usb_board_tab`. Fusion holds the USB board as one body. The export
    cuts it along x = −14.0 into the board without its tab and the tab; the two volumes add up
    to the volume of the Fusion body.

Left out, with the reason (`left_out` in the manifest has the counts):

- Every part, pad and copper body of the two boards, except J3. The board bodies
  `main_board_bare`, `usb_board_bare` and `usb_board_tab` are in the export as a reference for
  the position only.
- The two mould tools of the gasket (`RealMoldBotton`, `RealMoldTop`).
- Old, hidden stand-ins: the display block `LS02187` with its connector, the board block `PCB`,
  the USB board block `USB_PCB` and a second copy of the USB socket.
- A hidden study component with candidate routes of the USB flex and two assembly steps.

`visible_in_fusion` is the state of the eye icon of a body when the export ran. The housing and
the display were hidden on screen then, so 61 bodies carry `false`. The field says nothing
about the device.

**Materials.** No body has a material in Fusion: all carry the default of a new body ("Steel").
So `material` is `unknown` for every body. `fusion_appearance` is the look that the designer
set, a hint only. `class` is read from the name, the role and the appearance of the body.

## The boards in Fusion and in KiCad

Fusion holds a STEP of each board. Both are exports of the KiCad boards of this repository at
the commit that added this export (KiCad 10.0.4, `kicad-cli pcb export step --subst-models`).

- **Main board.** The board body has a volume of 3227.00 mm³ (outline, holes and slots). All 150
  parts of the STEP are in the place of their Fusion bodies. One box differs: the display
  connector J1 (503566-2102) by 0.15 mm in y, because Fusion holds another model of it. The
  Fusion copy also has bodies for copper, pads, vias, mask and silk.
- **USB board.** Within a box of 24.0 × 8.75 mm at x −14.0 … 10.0, y −33.70 … −24.95, with a tab
  at its −x end: x −18.1 … −14.0, y −27.70 … −24.95. Thickness 1.11 mm, z −11.60 … −10.49. The
  tab lies under the lower left corner of the main board and has the lands of the USB flex on
  its upper face.
- KiCad has a keep-out "H2 metal screw head" at H2. Fusion has no screw and no insert at H1 or
  H2. Under each hole the bottom housing has a boss 6 mm in diameter with a 3.2 mm hole, from
  z −9.4 to −5.4.

The outline of the main board is not a rectangle. It has its full width of 42.2 mm only near
its four corners. Between y −23 and y 23 it is about 35 mm wide and passes inside the housing
screws at x ±22, y ±20.5; between y −11 and y 11 it is about 29 mm wide, for the buttons. At
each housing screw at x ±12, y ±34.5 the edge has a notch. The openings besides H1 and H2: four
slots of 4.2 × 1.6 mm for the legs of the display cradle (at x ±12.5, y −14 and x ±12, y 23), a
slot for the backlight tail (x −10.2 … −5.8, y −19.0 … −16.6), a slot for the display cable
(x −4.8 … 3.8, y −20.85 … −18.05) and three holes of the programming connector.

## The USB flex and J3

The USB board and the main board are joined by a flat cable with four wires: ground, D−, D+
and VBUS.

- **J3** (Hirose FH34SRJ-6S-0.5SH, a drawing model) is on the back face of the main board in
  the lower left corner and opens to −y. Housing: x −17.81 … −12.81, y −25.69 … −22.79,
  z −6.44 … −5.48. Actuator: up to y −21.89. Six contacts 0.5 mm apart, x −16.56 … −14.06; pad 1
  is the one at −x. Pads 1 and 2 are ground, 3 is D−, 4 is D+, 5 and 6 are VBUS. Two hold-downs
  at x −17.56 and x −13.06 are soldered to ground.
- **The flex** (`usb_flex`) is 3.5 mm wide (x −17.06 … −13.56; 3.8 mm at its lands) and 0.11 mm
  thick. It is soldered to the tab of the USB board at z −10.49, rises in an S fold between
  y −27.95 and y −22.63, and its tail goes into J3 from −y at z −5.80. The stiffener of the tail
  (`usb_flex_stiffener`, 0.19 mm) is on the −z face, y −25.91 … −23.39. The shape of the fold is
  a calculation from the outline of `hardware/projects/USB_Flex`, not a measured part.
- **Room around it.** Battery pouch 3.21 mm, the two battery wires 9.0 mm and more, J3 to the
  bottom housing 0.67 mm. The flex passes the Kapton tape of the battery at 0.03 mm, and its
  lower bend touches the bottom housing (an overlap of 0.004 mm³).

## The display, layer by layer

Sharp LS021B7DD02. From the sky down, over the centre of the board:

| z from | z to | Layer | Body | Note |
| --- | --- | --- | --- | --- |
| 0.80 | 2.00 | Cover glass, 1.20 | `cover_glass_full` | Derived, see above. |
| 0.30 | 0.80 | Air, 0.50 | | |
| 0.05 | 0.30 | Front polarizer, 0.25 | `lcd_front_polarizer_border_nominal`, `lcd_active_area_32_4_x_43_2_visual` | One layer, modelled as a border and the active area. Marked nominal. |
| −0.15 | 0.05 | Colour filter glass, 0.20 | `lcd_cf_glass_…` | 35.4 × 47.7. |
| −0.35 | −0.15 | TFT glass, 0.20 | `lcd_tft_glass_…` | 35.4 × 48.6: x ±17.70, y −18.73 … 29.87. |
| −0.61 | −0.35 | Rear polarizer, 0.258 | `lcd_rear_polarizer_…` | 34.8 × 45.6. |
| −0.71 | −0.61 | Air, 0.10 | | The panel rests on four soft seats at its long edges (provisional). |
| −0.80 | −0.71 | Diffuser, 0.09 | `backlight_diffuser_assumed` | Assumed. |
| −1.07 | −0.80 | Light guide, 0.27 | `backlight_lightguide_assumed` | Assumed. |
| −1.15 | −1.07 | Reflector, 0.08 | `backlight_reflector_assumed` | Assumed. 33.8 × 45.75: x ±16.90, y −16.83 … 28.92. |
| −3.85 | −1.15 | Air, 2.70, with the board parts | | The shield cans reach z −1.61. |

The active area is 32.4 × 43.2 mm: x ±16.20, y −14.83 … 28.37. The backlight has an LED strip
at its −y edge (z −1.25 … −1.15, assumed) with four LEDs (illustrative), and a flex tail that
goes through the board slot to the back face (provisional). The display cable (thickness
0.10 mm, assumed) goes from the −y edge of the glass through its board slot to J1 on the back
face. The cradle (`one_piece_display_cradle`, z −5.95 … 0.70) carries the stack.

**No metal is modelled in the display:** no frame, no foil, no conductive coating on the glass.
The backlight is not a bought part with a drawing; its layers are the designer's assumption.

## The antennas

Distances are between boxes, in millimetres. A board part is a box from its KiCad model.
"Covers" is the share of the antenna's area that a body overlaps, seen from above, counted on a
grid: good to a few percent.

### The GNSS antenna area

The board has no GNSS antenna yet: no part and no copper. The KiCad rule area "Design 2 GNSS
antenna area (study)" keeps the lower end of the board for it: x −21.5 … 21.5, y −34.5 … −18.5,
which on the board is everything below y −18.5. The numbers below are for this area on the
front face. The GNSS module U1 (MAX-F11N, a provisional envelope) is on the back face at
x −9.75 … −0.05, y −1.55 … 8.55, down to z −7.90.

Board parts inside the area: C27, C31, C32 and L7 on the front face; J3, L101, L102 and the test
point TP6 on the
back face.

| Where | Body | Covers | Thickness |
| --- | --- | --- | --- |
| Above | Top housing (plastic) | 100 % | 0.5 … 5.8 |
| Above | Cover glass | 23 % | 1.20 |
| Above | Housing gasket | 4 % | up to 0.5 |
| Above | Display cable | 2 % | 0.10 |
| Below | Bottom housing (plastic) | 100 % | 1.4 and more |
| Below | Kapton tape of the battery | 27 % | |
| Below | USB board with its tab | 27 % | 1.11 |
| Below | Protection board of the battery | 17 % | 0.80 |
| Below | Battery pouch (it ends at y −19.84) | 4 % | |
| Below | USB flex | 3 % | |
| Below | J3 | 2 % | |

No layer of the display reaches the area: the TFT glass ends at y −18.73. The cover glass
ends at y −22.27.

Metal inside the outline of the area, seen from above:

- Four housing screws with their inserts at its edges: at x ±12, y −34.5 and at x ±22, y −20.5.
- The two USB board screws with their inserts at (±8, −26.95), z −14.4 … −8.8.
- The metal of the battery's protection board and the two cell tabs: y −23.7 … −18.8,
  z −11.4 … −11.1.
- The contacts and hold-downs of J3, and the wires of the USB flex.
- On the USB board, from KiCad: the shell of the USB socket, x ±5.0, y −33.70 … −25.94,
  z −10.95 … −5.74.

### Bluetooth antenna AE2

Printed copper on the front face at the top edge (the TI SWRA117D shape): box x −7.05 … 7.35,
y 26.00 … 31.40, with the feed at its −y edge. KiCad keeps x ±11.5, y 26.5 … 36.0 clear around
it; that zone is named "provisional enclosure fit" and reaches 2.4 mm past the board edge.

| Direction | Nearest metal | Distance |
| --- | --- | --- |
| ±x, +y, +z | None in a straight line. | |
| −y | SH1, the upper shield can (z up to −1.61) | 0.35 |
| −z | The battery pouch (aluminium laminate) | 5.08 below the copper, under 73 % of it |
| Any | J2, the SD card socket on the back face 2.55; `housing_screw8` 3.53; `housing_screw7` 3.80; `threaded_insert4` 3.87; `threaded_insert5` 4.14 | |

Above the copper, from the board up:

| Body | Covers | Thickness |
| --- | --- | --- |
| Display cradle (plastic) | 27 % | 1.2 … 3.1 |
| Backlight: reflector, light guide, diffuser (assumed) | 55 % | 0.44 together |
| Rear polarizer | 64 % | 0.26 |
| TFT glass and colour filter glass | 73 %: they end at y 29.87 | 0.40 together |
| Front polarizer | 64 % | 0.25 |
| Top housing (plastic) | 9 % | 0.80 |
| Cover glass | 100 % | 1.20 |

Below: the board, then the battery pouch under 73 % (it ends at y 30.16), then the bottom
housing, 3.0 mm and more.

## The battery

EEMB LP453048 with a protection board, modelled by the designer.

- Pouch (`battery_cell_pouch_body`): 30.5 × 50.0 × 4.9 mm at x −15.46 … 15.04, y −19.84 … 30.16,
  z −13.83 … −8.93. The gap from the back face of the board to the pouch is 3.57 mm.
- Protection board at the −y end: x ±15.0, y −24.0 … −20.4, z −12.15 … −11.35, with the two
  cell tabs (aluminium and nickel by their names), and Kapton tape around that end.
- Two wires (AWG28, outer diameter 0.63, "lead length provisional") go from the protection
  board in a loop over the +x half of the board to the plug at J4 on the back face. Black
  (ground): x −4.52 … 13.32, y −22.79 … −3.18. Red: x −3.52 … 12.32, y −22.79 … −4.18. Both
  z −9.93 … −5.92.
- The plug at J4 (a drawing model): x 5.95 … 8.55, y −16.9 … −13.1, z −6.84 … −5.64.

## Metal parts

In the export (`class: metal`, 56 bodies):

| Part | Count | Where |
| --- | --- | --- |
| Housing screws (316 stainless by the part name), head down | 8 | x ±12, y ±34.5 and x ±22, y ±20.5; z −14.6 … −1.0 |
| Threaded inserts in the top housing | 8 | The same places; z −4.0 … −1.5 |
| USB board screws (18-8 stainless by the part name) | 2 | (8, −26.95) and (−8, −26.95); z −14.4 … −8.8 |
| Threaded inserts in the bottom housing | 2 | Under those screws; z −14.1 … −11.6 |
| Button springs (steel by the appearance) | 4 | Along x at y ±7.875, z −6.0; x ±20.75 … ±26.25, 6 mm in diameter |
| Button retaining rings | 4 | x ±16.88 … ±17.48, 5.9 mm in diameter |
| Battery: cell tabs, solder tabs, pads and leads of the protection board | 18 | y −23.7 … −18.8, z −11.4 … −11.1 |
| Contacts of the battery plug | 2 | At J4 |
| J3: six contacts and two hold-downs | 8 | x −17.76 … −12.86, y −25.59 … −22.41, z −6.29 … −5.44 |

Conductors of another class: the battery pouch (`battery`); the two battery wires, the USB
flex, the display cable and the backlight tail (`cable`); the copper of the three boards
(`board`).

On the boards, so not in the export, from the KiCad models: the two shield cans SH1 and SH2
(each 16.9 × 16.9, z −3.76 … −1.61, at y 8.75 … 25.65 and y −12.45 … 4.45); on the back face the
GNSS module U1, the SD socket J2, the buzzer BZ1, the four switches and the connectors; on the
USB board the shell of the USB socket.

The mount has no metal in Fusion, and no screws hold it.

## What the housing fixes, and the free height

- **Housing.** Top and bottom housing meet near z −4 … 0 with the gasket between them. The 8
  screws go from below through the bottom housing into the inserts of the top housing.
- **Main board.** Under the back face the bottom housing has pads at z −5.40, with a gap of
  0.05 mm to the board: one at the centre of the top edge (x ±10.0, y 30.85 … 34.1) and one in
  each lower corner (x ±14.3 … ±21.6, y −33.7 … −27.7). Above the front face the cradle has six
  feet at z −3.80, a gap of 0.05 mm: at (±9.4, 23.0), (±14.8, 23.0) and (±12.5, −17.3). The four
  legs of the cradle go through the board slots and end below the back face. What presses the
  cradle down is not determined.
- **Display.** In the cradle, on the four soft seats.
- **Cover glass.** In the recess of the top housing, flush with its top at z 2.00. No adhesive is
  modelled.
- **Battery.** On the floor of the bottom housing, see the open points.
- **USB board.** Held by two screws from above into two inserts of the bottom housing. The USB
  gasket is at the socket, y −34.1 … −33.1.
- **Buttons.** Four, two on each long side, sliding along x at y ±7.875, z −6.0. Each tip is at
  x ±16.0, 1.21 mm from the box of its switch (SW1 at −x +y, SW2 at −x −y, SW3 at +x +y, SW4 at
  +x −y).
- **Mount.** Under the bottom housing, z −21.5 … −16.5, around the z axis.

Free height over the board, on a 1 mm grid, to the first body of the export
(`views/14_free_height_over_board_faces.png`):

| Face | First body | Share of the board | Free height |
| --- | --- | --- | --- |
| Front | Backlight reflector (assumed) | 64 % | 2.70 |
| Front | Top housing | 27 % | 0.45 … 4.15, median 3.85 |
| Front | Display cradle | 6 % | 0.05 … 2.39 |
| Back | Battery pouch | 56 % | 3.57 |
| Back | Bottom housing | 17 % | 0.05 … 8.15, median 6.65 |
| Back | Kapton tape of the battery | 10 % | 3.54 … 5.60 |
| Back | USB board | 7 % | 5.13 |
| Back | Display cable, backlight tail, battery plug, at their connectors | 6 % | 0.10 … 0.40 |
| Back | J3 and the tail of the USB flex | 1 % | 0.09 … 0.75 |

Tightest board parts: the shield cans, 0.46 under the backlight reflector; U4, 0.50 under the
cradle. On the back face the GNSS module U1 has 1.02, the buzzer 1.39 and the SD socket 1.56 to
the battery; SW4 has 1.12 to a battery wire.

## Open points: every guess and gap

Guesses made for the export:

1. `cover_glass_full` is a guess of the real pane: the outline and thickness of the test frame.
   The real glass, its material, its print and its adhesive are not in Fusion.
2. The class of each body is a reading of its name and look. The least certain: the mount
   (plastic, from the look of the housing), the cradle (plastic), the gaskets (other).
3. The bore of the simple inserts (1.6 mm) and the closed shape of the retaining rings.
4. The export takes the unsaved state on screen, not a clean saved version. Saving the design
   as a new version and exporting again would tie the folder to one version.
5. The folded shape of the USB flex is a calculation, see above.

Gaps in the Fusion design that a simulation must know:

6. No material is set on any body.
7. The display has no metal and its backlight is assumed. The real module may have a metal
   frame or a reflector foil; a drawing of the backlight would settle it.
8. The mount is version 1 of an imported model, hidden, with no screws and no metal. A bike
   mount and a handlebar are not modelled.
9. No screws at H1 and H2, although the bottom housing has bosses there and KiCad reserves a
   metal screw head at H2.
10. The battery wires are provisional in length and route.
11. The battery plug, J3 and the display cable are drawing models or have an assumed thickness.
12. The GNSS antenna was not in KiCad when the export was made, so the export does not show it;
    the printed antenna in `OBC_PCB` came later. The antenna keep-out of the Bluetooth antenna
    was named provisional in KiCad.
13. Three items of the Fusion timeline carry a warning: two captured positions of an earlier
    place of J3, and one pasted copy of the battery plug.

Faults in the model, as found (overlaps of solids):

14. The battery pouch enters the floor of the bottom housing by 0.33 mm (428 mm³, z −13.83 …
    −13.50); the Kapton tape by 0.31 mm.
15. The gasket overlaps the top housing by 229 mm³ and the bottom housing by 9 mm³: it is
    modelled uncompressed.
16. The head of each housing screw enters the bottom housing by 0.5 mm (1.6 mm³ each).
17. Small overlaps, each under 0.5 mm³: O-rings and springs with the housing and the buttons,
    the retaining rings with the buttons, the gasket with the 8 inserts, the battery tabs with
    the pouch and the protection board, the LED strip with the backlight tail.
18. The lower bend of the USB flex touches the bottom housing, and the flex passes the Kapton
    tape at 0.03 mm.
19. The connectors mate as overlapping boxes (plug in J4, flex in J3, display cable in J1); this
    is the fit, not a fault. The black battery wire ends in the housing of its plug.
