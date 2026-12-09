# Device model, exported from Fusion

**Fusion is the master.** This folder is an export of the Autodesk Fusion design **"The Real
Thing"** (project OpenBikeComputer), **version 32**, as it was open on the owner's machine: with
unsaved changes on top of version 32, and with the timeline marker at item 330 of 334. Nobody
edits these files. To change the device, change the Fusion design and export again.

The export is the input of the radio simulation of the main board: the housing, the display, the
battery and the mount around the two antennas. It holds no board parts; the boards come from
KiCad (`hardware/projects/OBC_PCB`, `hardware/projects/USB_Baseboard`).

| File | What |
| --- | --- |
| `assembly.step` | The whole device, 98 solid bodies, in millimetres. Each solid has the `name` of its entry in `manifest.json`; the components keep the names of the Fusion components. |
| `bodies/` | Each body as a binary STL in millimetres, in the coordinates of the assembly. |
| `manifest.json` | The source design, the coordinate system, one entry per body, and the groups of bodies that were left out. |
| `views/` | 14 pictures: six standard views, an overview, two exploded views, two cuts through each antenna, and a map of the free height over the board. Each picture has its caption in the image. |

## How the export was made

- The Fusion design was only read. Nothing in it was changed, hidden, shown or saved.
- A script copied the chosen bodies, in world coordinates, into a new untitled Fusion document.
  That document made `assembly.step` and the pictures of the views, and was closed without
  saving.
- The STL files come from Fusion's mesher with a surface tolerance of 0.005 mm. The boxes of the
  meshes equal the boxes of the solids within 0.005 mm. The volume of a mesh is up to 3.5 % under
  the solid on thin round parts (springs, wires). `volume_mm3` in the manifest is the exact
  volume of the solid.
- The cut pictures and the height map were drawn from the STL files. The dashed boxes in them are
  board parts, taken as boxes from the KiCad models that Fusion holds.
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
| Board front face | z = −3.850. This is the KiCad front: the processor, the shield cans, the GNSS module and both antennas. It faces the display. |
| Board back face | z = −5.354. It faces the battery. |
| Device | x −27.50 … 27.50, y −38.50 … 38.50, z −21.50 … 2.00. |

The two face heights are the faces of the board body, which is 1.504 mm thick: the laminate
without the outer copper. The copper adds 0.035 mm on each side. A KiCad STEP of the main board
(`kicad-cli pcb export step`) fits with `z = KiCad z − 5.354`; one of the USB board with
`z = KiCad z − 11.600`, x and y as above.

## What is in the export, and what is not

`manifest.json` gives each body's `shape`:

- **As in Fusion** (68 bodies): both housings, the four buttons and their springs, the housing
  gasket, the USB gasket, the display cradle, the display and backlight layers, the flat cables,
  the battery with its protection board, tape, wires and plug.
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
- **Derived** (1 body): `cover_glass_full`. The cover glass in Fusion is a printed test frame
  with a window of 34.4 × 45.87 mm. The export fills the window: a full pane with the outline of
  the frame (46.6 × 58.07 mm, corners as in the frame), 1.2 mm thick, at z 0.80 … 2.00. This
  body does not exist in Fusion.

Left out, with the reason (`left_out` in the manifest has the counts):

- Every part, pad and copper body of the two boards. The bare board bodies `main_board_bare` and
  `usb_board_bare` are in the export as a reference for the position only.
- The two mould tools of the gasket (`RealMoldBotton`, `RealMoldTop`).
- Old, hidden stand-ins: the display block `LS02187` with its connector, the board block `PCB`,
  the USB board block `USB_PCB` and a second copy of the USB socket.

Bodies that are hidden in Fusion but belong to the device are in the export, and the manifest
marks them (`visible_in_fusion: false`): the housing gasket, the 8 housing screws, the 10
inserts and the mount.

**Materials.** No body has a material in Fusion: all carry the default of a new body ("Steel").
So `material` is `unknown` for every body. `fusion_appearance` is the look that the designer
set, a hint only. `class` is read from the name, the role and the appearance of the body.

## The boards in Fusion and in KiCad

Fusion holds a STEP of each board. Both were compared with a fresh export of the KiCad boards
of this repository at the commit that added this folder (KiCad 10.0.4).

- **Main board:** the same. The board body has the same volume (3200.12 mm³: outline, holes and
  slots), and all 150 parts are in the same place within 0.011 mm. One difference: the box of
  the display connector J1 (503566-2102) differs by 0.15 mm in y, because Fusion holds another
  model of it. The Fusion copy also has bodies for copper, pads, vias, mask and silk.
- **USB board:** the same. Board 24.0 × 8.75 × 1.11 mm at x −14.0 … 10.0, y −33.70 … −24.95,
  z −11.60 … −10.49; its four parts are in place within 0.005 mm.
- KiCad has a keep-out "H2 metal screw head" at H2. Fusion has no screw and no insert at H1 or
  H2. Under each hole the bottom housing has a boss 6 mm in diameter with a 3.2 mm hole, from
  z −9.4 to −5.4.

The board body has these openings besides H1 and H2: four slots 1.6 mm wide for the legs of the
display cradle (near x ±12.5, y −14 and x ±12, y 23), a slot for the backlight tail (x −10.2 …
−5.8, y −19.0 … −16.6), a slot for the display cable (x −4.8 … 3.8, y −20.85 … −18.05), three
holes of the programming connector, and a notch in the edge at each of the 8 housing screws
(x ±12, y ±34.5 and x ±22, y ±20.5).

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

### GNSS antenna ANT1

Taoglas GGBLA.125.A on the front face, lower right: box x 8.50 … 18.50, y −28.10 … −24.90,
z −3.76 … −2.26. The KiCad zone "GNSS RF reservation" is x 5.0 … 20.3, y −27.95 … −18.0.

| Direction | Nearest metal | Distance |
| --- | --- | --- |
| +x | None. | |
| −x | U1, the GNSS module (its can) | 4.75 |
| +y | A button retaining ring | 14.07 |
| −y | `housing_screw3` | 4.90 |
| +z | None. | |
| −z | `usb_board_screw1` | 5.04 |
| Any | `housing_screw2` 3.52, `threaded_insert2` 3.87, the shell of the USB socket on the USB board 4.02 | |

- Above: air for 2.26 mm, then the top housing, 2.00 mm of plastic (z 0.00 … 2.00) over the
  whole antenna. The display covers 0 % of it; the cover glass does not reach it.
- Below: the board, then the bottom housing under the whole antenna. The USB board covers 11 %
  of it, `usb_board_screw1` 7 %, `threaded_insert9` 3 %. The battery covers 0 %.

### Bluetooth antenna AE2

Printed copper on the front face at the top edge (the TI SWRA117D shape): box x −7.05 … 7.35,
y 26.00 … 31.40, with the feed at its −y edge. KiCad keeps x ±11.5, y 26.5 … 36.0 clear around
it; that zone is named "provisional enclosure fit" and reaches 2.4 mm past the board edge.

| Direction | Nearest metal | Distance |
| --- | --- | --- |
| ±x, +y, +z | None in a straight line. | |
| −y | SH1, the upper shield can (z up to −1.61) | 0.35 |
| −z | The battery pouch (aluminium laminate) | 5.08 below the copper, under 73 % of it |
| Any | J2, the SD card socket on the back face 2.56; `housing_screw8` 3.53; `housing_screw7` 3.80; `threaded_insert4` 3.87; `threaded_insert5` 4.14 | |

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
- Two wires (AWG28, outer diameter 0.63, "lead length provisional") go from the pads of the
  protection board along the −x side (x −14.3 … −4.0, y −23.0 … 0.9, z −9.76 … −5.92) to the
  plug at J4 on the back face (plug x −4.0 … −0.2, y ±1.3). The plug is a drawing model.

## Metal parts

In the export (`class: metal`, 48 bodies):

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

Conductors of another class: the battery pouch (`battery`); the two battery wires, the USB
flex, the display cable and the backlight tail (`cable`); the copper of the three boards
(`board`).

On the boards, so not in the export, from the KiCad models: the two shield cans SH1 and SH2
(each 16.9 × 16.9, z −3.76 … −1.61, at y 8.75 … 25.65 and y −12.45 … 4.45); the GNSS module U1
(x −6.35 … 3.75, y −32.2 … −22.5, up to z −1.30); on the back face the SD socket J2, the buzzer
BZ1, the four switches and the connectors; on the USB board the shell of the USB socket
(x ±5.0, y −33.70 … −25.94, z −10.95 … −5.74).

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
| Front | Backlight reflector (assumed) | 65 % | 2.70 |
| Front | Top housing | 24 % | 0.45 … 4.15, median 3.85 |
| Front | Display cradle | 6 % | 0.05 … 2.39 |
| Front | USB flex, at its connector J3 | 2 % | 0.44 |
| Back | Battery pouch | 56 % | 3.57 |
| Back | Bottom housing | 17 % | 0.05 … 8.15, median 6.65 |
| Back | Kapton tape of the battery | 10 % | 3.54 … 5.60 |
| Back | USB board | 6.5 % | 5.13 |
| Back | Display cable, backlight tail, battery plug, at their connectors | 6 % | 0.10 … 0.40 |

Tightest board parts: the shield cans, 0.46 under the backlight reflector; U4, 0.50 under the
cradle; SW2, 0.43 to a battery wire. The GNSS module U1 has 1.60 to the top housing, the
GNSS antenna 2.26. On the back face the buzzer has 1.39 and the SD socket 1.56 to the battery.

## Open points: every guess and gap

Guesses made for the export:

1. `cover_glass_full` is a guess of the real pane: the outline and thickness of the test frame.
   The real glass, its material, its print and its adhesive are not in Fusion.
2. The class of each body is a reading of its name and look. The least certain: the mount
   (plastic, from the look of the housing), the cradle (plastic), the gaskets (other).
3. The bore of the simple inserts (1.6 mm) and the closed shape of the retaining rings.
4. The export takes the unsaved state on screen, not a clean saved version. Saving the design
   as a new version and exporting again would tie the folder to one version.

Gaps in the Fusion design that a simulation must know:

5. No material is set on any body.
6. The display has no metal and its backlight is assumed. The real module may have a metal
   frame or a reflector foil; a drawing of the backlight would settle it.
7. The mount is version 1 of an imported model, hidden, with no screws and no metal. A bike
   mount and a handlebar are not modelled.
8. No screws at H1 and H2, although the bottom housing has bosses there and KiCad reserves a
   metal screw head at H2.
9. The battery wires are provisional in length and route.
10. The battery plug, the USB flex connector and the display cable are drawing models or have an
    assumed thickness.
11. The antenna keep-out of the Bluetooth antenna is named provisional in KiCad.

Faults in the model, as found (overlaps of solids):

12. The battery pouch enters the floor of the bottom housing by 0.33 mm (428 mm³, z −13.83 …
    −13.50); the Kapton tape by 0.31 mm.
13. The gasket overlaps the top housing by 229 mm³ and the bottom housing by 9 mm³: it is
    modelled uncompressed.
14. The head of each housing screw enters the bottom housing by 0.5 mm (1.6 mm³ each).
15. Small overlaps, each under 0.5 mm³: O-rings and springs with the housing and the buttons,
    the retaining rings with the buttons, the gasket with the 8 inserts, the battery tabs with
    the pouch and the protection board, the LED strip with the backlight tail.
16. The connectors mate as overlapping boxes (plug in J4, flex in J3, display cable in J1); this
    is the fit, not a fault.
