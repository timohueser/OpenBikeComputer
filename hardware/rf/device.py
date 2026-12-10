"""The device around the main board, for the antenna models: housing, display, battery, mount.

The shapes come from the export of the Fusion design (`hardware/enclosure/export`): one STL per
body, in the coordinates of the board models. `run` mounts the export as /device. The Fusion
design sets no material, so what each body is made of and what it is tied to is set here, from
data sheets, part names and the owner. Each unknown is an option with a range (`OPTIONS`).

Thin conductors are drawn here as sheets and lines along the route of their body in the export,
because a mesh 0.1 mm thick falls between the grid lines: the display's metal layer, the cables,
the battery's wires and its protection board. A conductor reaches the board through a metal block
in the place of its connector. The grid puts each sheet on its nearest line, so a gap narrower
than a cell closes: the cables under the board touch its ground along their run.

Stand-ins for shapes the export lacks or draws too finely for the grid: the coil springs of the
buttons are solid cylinders, the USB socket is a box, the holder on the bike is a cylinder and the
handlebar a tube through the edge of the model, the hand a block.
"""

import json
import os

import numpy as np

import common

EXPORT = "/device"

# name: (default, values). A value names one end of a range, or a choice.
OPTIONS = {
    # The plastic of the housing, the buttons, the display cradle and the device's own mount.
    "housing": ("mid", ("off", "low", "mid", "high")),
    "cover": ("mid", ("off", "low", "mid", "high")),        # the cover glass
    # glass: the display's glasses, films and backlight sheets, no metal; floating: and its metal
    # layer; tied: that layer joined to the display cable.
    "display": ("tied", ("off", "glass", "floating", "tied")),
    "layer": ("active", ("active", "panel")),               # how far the display's metal layer reaches
    # flex: the backlight's LED strip and tail, metal and tied to the board; foil: and a metal reflector.
    "backlight": ("flex", ("off", "flex", "foil")),
    # floating: the cell and its protection board; leads: joined to the board by its wires.
    "battery": ("leads", ("off", "floating", "leads")),
    "metal": ("on", ("off", "on")),                         # housing screws, inserts, springs, retaining rings
    # The USB board with its socket, screws and flex. It is not routed yet. bare: no copper but a
    # ground track from the flex to the socket's shell; ground: poured, and tied to its screws.
    "usb": ("ground", ("off", "bare", "ground")),
    # larger: wider by USB_GROWN on each side. Inwards the battery's protection board leaves no room.
    "usb_size": ("today", ("today", "larger")),
    # How the flex joins the USB board to the main board. coils: through the parts the owner
    # chose, a coil in VBUS and in GND and a common-mode choke on D+ and D-; metal: plain wires,
    # as drawn; loose: not at all.
    "link": ("coils", ("metal", "coils", "loose")),
    # The long copper antenna's copper over the USB socket: joined to nothing, gone, or tied to
    # the main ground by a strip on the back layer under the trace. Other antennas have none.
    "patch": ("floating", ("off", "floating", "tied")),
    "mount": ("none", ("none", "plastic", "metal")),        # the holder on the bike; metal comes with a handlebar
    "hand": ("off", ("off", "on")),
    "fr4": ("mid", ("low", "mid", "high")),                 # the main board's laminate
    "copper": ("lossless", ("lossless", "real")),           # the antenna copper
}

# Relative permittivity and loss tangent.
PLASTIC = {"low": (2.6, 0.005), "mid": (3.2, 0.012), "high": (4.0, 0.02)}      # PP and ABS to filled PA
COVER = {"low": (6.0, 0.005), "mid": (7.0, 0.01), "high": (7.8, 0.02)}        # plain and hardened glass
FR4 = {"low": (4.0, 0.015), "mid": (4.2, 0.02), "high": (4.4, 0.025)}
LCD_GLASS = (5.5, 0.005)        # display glass, free of alkali
FILM = (3.0, 0.01)              # polarizers, light guide, sheets, tape, rubber
HAND = (40.0, 1.0)              # permittivity and conductivity (S/m): skin, muscle and bone together
COPPER = (5.8e7, 35e-6)         # conductivity (S/m) and thickness (m)
# The device's metal lies over the board's pours (3) and openings (5), so its cables pass the slots.
METAL_OVER = 6

HOUSING = ["top_housing", "bottom_housing", "button1", "button2", "button3", "button4",
           "one_piece_display_cradle", "mount_garmin_quarter_turn"]
RUBBER = ["housing_gasket", "usb_gasket", *(f"button{i}_o_ring" for i in range(1, 5)),
          *(f"soft_edge_seats_provisional_{i}" for i in range(1, 5))]
DISPLAY_GLASS = ["lcd_tft_glass_35_4_x_48_6_x_0_200", "lcd_cf_glass_35_4_x_47_7_x_0_200"]
DISPLAY_FILMS = ["lcd_rear_polarizer_34_8_x_45_6_x_0_258", "lcd_front_polarizer_border_nominal",
                 "lcd_active_area_32_4_x_43_2_visual", "backlight_lightguide_assumed", "backlight_diffuser_assumed"]
METAL = [*(f"housing_screw{i}" for i in range(1, 9)), *(f"threaded_insert{i}" for i in range(1, 9)),
         *(f"button{i}_retaining_ring" for i in range(1, 5))]
SPRINGS = [f"button{i}_spring" for i in range(1, 5)]
USB = ["usb_board_screw1", "usb_board_screw2", "threaded_insert9", "threaded_insert10"]

# Drawn conductors: (x0, y0, z0, x1, y1, z1), flat in one axis for a sheet, in two for a wire.
# `BACK` and `FRONT` stand for the faces of the board, which differ between the antenna models.
BACK, FRONT = "back", "front"
UNDER = -5.65                   # the cables under the board share one height
# The display's metal: the reflective pixel electrodes on the lower glass and the common
# electrode on the upper one face each other across a layer of liquid crystal a few microns thick.
DISPLAY_Z = -0.15
LAYER = {"active": (-16.2, -14.83, 16.2, 28.37), "panel": (-17.7, -18.73, 17.7, 29.87)}
DISPLAY_CABLE = [
    (-3.3, -20.6, DISPLAY_Z, 3.3, -19.6, DISPLAY_Z),        # bonded at the edge of the lower glass
    (-3.3, -20.6, UNDER, 3.3, -20.6, DISPLAY_Z),            # down through its slot
    (-3.3, -20.6, UNDER, 3.3, -6.4, UNDER),                 # under the board to J1
    (-3.3, -7.8, UNDER, 3.3, -5.06, BACK),                  # J1
]
BACKLIGHT = [
    (-16.9, -17.93, -1.2, 16.9, -16.83, -1.2),              # the LED strip
    (-9.7, -18.7, -1.2, -6.3, -17.4, -1.2),
    (-9.7, -18.7, UNDER, -6.3, -18.7, -1.2),                # down through its slot
    (-9.7, -18.7, UNDER, -6.3, -8.5, UNDER),
    (-9.7, -9.45, UNDER, -6.3, -5.4, BACK),                 # J6
]
REFLECTOR = (-16.9, -16.2, -1.2, 16.9, 28.92, -1.2)
BATTERY = [
    (-9.7, -22.1, -11.3, -5.7, -19.5, -11.3),               # the cell's tabs into the pouch
    (5.3, -22.1, -11.3, 9.3, -19.5, -11.3),
    (-15.0, -24.0, -11.3, 15.0, -20.4, -11.3),              # the protection board
]
# The plugs of the flex (J3) and of the battery (J4) as drawn, and moved for an antenna that needs
# the bottom strip: J3's pins end at the strip's edge, and J4 sits on the back above the ground edge.
J3 = {"drawn": (-12.35, -28.75, -8.55, -20.75), "moved": (-15.85, -26.0, -12.5, -18.0)}
BATTERY_LEADS = {
    "drawn": [
        (-12.5, -23.0, -11.3, -12.5, -23.0, -7.5),
        (-12.5, -23.0, -7.5, -12.5, 0.6, -7.5),             # along the side of the cell
        (-12.5, 0.6, -7.5, -2.3, 0.6, -7.5),
        (-2.3, 0.6, -7.5, -2.3, 0.6, BACK)],                # the plug in J4
    "moved": [
        (-12.5, -20.5, -11.3, -12.5, -20.5, -7.5),
        (-12.5, -20.5, -7.5, 7.25, -20.5, -7.5),            # along the lower end of the cell, over ground
        (7.25, -20.5, -7.5, 7.25, -15.4, -7.5),
        (7.25, -15.4, -7.5, 7.25, -15.4, BACK)],            # the plug in J4
}
USB_PARTS = [
    (-5.0, -33.7, -10.95, 5.0, -25.94, -5.74),              # the socket's shell, on the USB board's ground
    (-12.25, -27.4, -10.48, -18.2, -23.0, -10.48),          # the flex, from its connector
]
FLEX_Y, FLEX_Z = (-27.4, -23.0), -3.35                      # the flex under the board, and its height over it
LINK = 0.6                      # the flex's last piece before J3, which "link" makes metal, parts or a gap
# The chosen parts (Coilcraft 0603DC-47N twice, Wuerth 744233900) side by side, as one resistor,
# coil and capacitor fitted over 1.1 to 1.7 GHz; at 2.4 GHz the fit is about 10 % off.
COILS = {"R": 600.0, "L": 19e-9, "C": 0.22e-12}
USB_GROWN = 3.0                 # mm the larger USB board grows left and right, above the housing screws
USB_TRACK = (-12.25, -27.2, -10.48, -5.0, -27.2, -10.48)    # ground from the flex to the shell
HOLDER = (15.0, -31.5, -21.5)   # radius and heights of the holder under the device's mount
BAR = (15.9, -47.4)             # radius and height of the handlebar's axis, along x under the centre
HAND_BOX = (27.5, -35.0, -20.0, 45.5, 5.0, 2.0)  # fingers along the right side, at the lower buttons


def options(text):
    """Options from "name=value,...", starting from the defaults ("all") or from no body ("none")."""
    chosen = {name: default for name, (default, _) in OPTIONS.items()}
    for item in filter(None, text.split(",")):
        if item == "none":
            chosen.update({name: values[0] for name, (_, values) in OPTIONS.items() if values[0] in ("off", "none")})
            continue
        if item == "all":
            continue
        name, value = item.split("=")
        if value not in OPTIONS[name][1]:
            raise SystemExit(f"{name} is one of {', '.join(OPTIONS[name][1])}, not {value}")
        chosen[name] = value
    return chosen


def describe(chosen):
    return ",".join(f"{name}={value}" for name, value in chosen.items())


def _manifest():
    with open(os.path.join(EXPORT, "manifest.json")) as f:
        return {body["name"]: body for body in json.load(f)["bodies"]}


def _dielectric(csx, name, eps_tan, f_ref):
    return common.lossy(csx, name, *eps_tan, f_ref)


def _overlaps(body, rect):
    return rect is not None and all(body["min"][a] < rect[a + 2] and body["max"][a] > rect[a] for a in (0, 1))


def _boxes(material, boxes, back, front, priority):
    faces = {BACK: back, FRONT: front}
    for x0, y0, z0, x1, y1, z1 in boxes:
        material.AddBox([x0, y0, faces.get(z0, z0)], [x1, y1, faces.get(z1, z1)], priority=priority)


def add(csx, chosen, f_ref, back, front, clear=None, places="drawn"):
    """Puts the device's bodies into a model and returns grid lines (xs, ys, zs) at their faces.
    The lines of every body of the export come back whatever is chosen, so that the variants
    share one grid; the holder, the handlebar and the hand add theirs only when present. Metal
    parts that would reach into the rectangle `clear` (x0, y0, x1, y1) of a board are left out.
    `places` names where the plugs of the flex and the battery sit (`J3`, `BATTERY_LEADS`)."""
    bodies = _manifest()
    lines = [[], [], []]
    j3x0, j3y0, j3x1, j3y1 = J3[places]
    leads = BATTERY_LEADS[places]
    # The flex rises outside the board's left edge and turns sideways there, into J3's band.
    middle, half = (j3y0 + j3y1) / 2, (FLEX_Y[1] - FLEX_Y[0]) / 2
    band = (middle - half, middle + half)
    flex = [(-18.2, min(FLEX_Y[0], band[0]), -10.48, -18.2, max(FLEX_Y[1], band[1]), FLEX_Z),
            (-18.2, band[0], FLEX_Z, j3x0 - LINK, band[1], FLEX_Z), (j3x0, j3y0, FRONT, j3x1, j3y1, FLEX_Z)]

    def stl(material, names, priority):
        for name in names:
            body = bodies[name]
            material.AddPolyhedronReader(os.path.join(EXPORT, body["file"]), priority=priority).ReadFile()

    for body in bodies.values():
        for axis in range(3):
            lines[axis] += [body["min"][axis], body["max"][axis]]
    # A grid line through the middle of each small metal part keeps it whole on the grid.
    for name in METAL + USB + ["usb_board_bare"]:
        lo, hi = np.array(bodies[name]["min"]), np.array(bodies[name]["max"])
        for axis in range(3):
            lines[axis].append(float((lo[axis] + hi[axis]) / 2))
    for x0, y0, z0, x1, y1, z1 in DISPLAY_CABLE + BACKLIGHT + [REFLECTOR] + BATTERY + leads + USB_PARTS + flex + [USB_TRACK]:
        lines[0] += [x0, x1]
        lines[1] += [y0, y1]
        lines[2] += [z for z in (z0, z1) if z not in (BACK, FRONT)]
    for x0, y0, x1, y1 in LAYER.values():
        lines[0] += [x0, x1]
        lines[1] += [y0, y1]
    lines[2].append(DISPLAY_Z)

    metal = csx.AddMetal("device metal")
    if chosen["housing"] != "off":
        stl(_dielectric(csx, "housing", PLASTIC[chosen["housing"]], f_ref), HOUSING, -4)
        stl(_dielectric(csx, "rubber", FILM, f_ref), RUBBER, -3)
    if chosen["cover"] != "off":
        stl(_dielectric(csx, "cover glass", COVER[chosen["cover"]], f_ref), ["cover_glass_full"], -2)
    if chosen["display"] != "off":
        stl(_dielectric(csx, "display glass", LCD_GLASS, f_ref), DISPLAY_GLASS, -2)
        films = DISPLAY_FILMS + ([] if chosen["backlight"] == "foil" else ["backlight_reflector_assumed"])
        stl(_dielectric(csx, "display films", FILM, f_ref), films, -3)
    if chosen["display"] in ("floating", "tied"):
        x0, y0, x1, y1 = LAYER[chosen["layer"]]
        metal.AddBox([x0, y0, DISPLAY_Z], [x1, y1, DISPLAY_Z], priority=METAL_OVER)
        _boxes(metal, DISPLAY_CABLE, back, front, METAL_OVER)
        if chosen["display"] == "tied":
            metal.AddBox([-3.3, -19.6, DISPLAY_Z], [3.3, y0, DISPLAY_Z], priority=METAL_OVER)
    if chosen["backlight"] != "off":
        _boxes(metal, BACKLIGHT + ([REFLECTOR] if chosen["backlight"] == "foil" else []), back, front, METAL_OVER)
    if chosen["battery"] != "off":
        stl(metal, ["battery_cell_pouch_body"], METAL_OVER)
        stl(_dielectric(csx, "tape", FILM, f_ref), ["battery_kapton_tape"], -3)
        _boxes(metal, BATTERY + (leads if chosen["battery"] == "leads" else []), back, front, METAL_OVER)
    if chosen["metal"] == "on":
        stl(metal, [n for n in METAL if not _overlaps(bodies[n], clear)], METAL_OVER)
        for name in SPRINGS:
            (x0, y0, z0), (x1, y1, z1) = bodies[name]["min"], bodies[name]["max"]
            metal.AddCylinder([x0, (y0 + y1) / 2, (z0 + z1) / 2], [x1, (y0 + y1) / 2, (z0 + z1) / 2], (y1 - y0) / 2, priority=METAL_OVER)
    if chosen["usb"] != "off":
        stl(metal, USB, METAL_OVER)
        _boxes(metal, USB_PARTS + flex, back, front, METAL_OVER)
        link = ([j3x0 - LINK, band[0], FLEX_Z], [j3x0, band[1], FLEX_Z])
        if chosen["link"] == "metal":
            metal.AddBox(*link, priority=METAL_OVER)
        elif chosen["link"] == "coils":
            csx.AddLumpedElement("usb link", ny="x", caps=True, **COILS).AddBox(*link, priority=METAL_OVER)
        board = metal if chosen["usb"] == "ground" else _dielectric(csx, "usb board", FR4["mid"], f_ref)
        stl(board, ["usb_board_bare"], METAL_OVER if board is metal else -2)
        if chosen["usb"] == "bare":
            _boxes(metal, [USB_TRACK], back, front, METAL_OVER)
        if chosen["usb_size"] == "larger":
            (x0, _, z0), (x1, y1, z1) = bodies["usb_board_bare"]["min"], bodies["usb_board_bare"]["max"]
            y0 = bodies["housing_screw3"]["max"][1]
            for gx0, gx1 in ((x0 - USB_GROWN, x0), (x1, x1 + USB_GROWN)):
                board.AddBox([gx0, y0, z0], [gx1, y1, z1], priority=METAL_OVER if board is metal else -2)
            lines[0] += [x0 - USB_GROWN, x1 + USB_GROWN]
            lines[1].append(y0)
    if chosen["mount"] != "none":
        radius, bottom, top = HOLDER
        holder = metal if chosen["mount"] == "metal" else _dielectric(csx, "holder", PLASTIC["mid"], f_ref)
        holder.AddCylinder([0, 0, bottom], [0, 0, top], radius, priority=METAL_OVER if holder is metal else -4)
        lines[0] += [-radius, radius]
        lines[1] += [-radius, radius]
        lines[2].append(bottom)
        if chosen["mount"] == "metal":
            radius, z = BAR
            # Through the edge of the model: a handlebar is longer than the model is wide.
            metal.AddCylinder([-1e4, 0, z], [1e4, 0, z], radius, priority=METAL_OVER)
            lines[1] += [-radius, radius]
            lines[2] += [z - radius, z + radius]
    if chosen["hand"] == "on":
        x0, y0, z0, x1, y1, z1 = HAND_BOX
        eps, kappa = HAND
        csx.AddMaterial("hand", epsilon=eps, kappa=kappa).AddBox([x0, y0, z0], [x1, y1, z1], priority=-1)
        lines[0] += [x0, x1]
        lines[1] += [y0, y1]
        lines[2] += [z0, z1]

    # Lines closer than half a millimetre would only make small cells away from the antenna.
    thinned = []
    for axis in lines:
        keep = []
        for line in sorted(axis):
            if not keep or line - keep[-1] >= 0.5:
                keep.append(line)
        thinned.append(keep)
    return thinned
