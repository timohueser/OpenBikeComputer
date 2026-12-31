"""The device around the main board, for the antenna models: housing, display, battery, mount.

The shapes come from the export of the Fusion design (`hardware/enclosure/export`): one STL per
body, in the coordinates of the board models. `run` mounts the export as /device. The Fusion
design sets no material, so what each body is made of and what it is tied to is set here, from
data sheets, part names and the owner. Each unknown is an option with a range (`OPTIONS`).

Thin conductors are drawn here as sheets and lines along the route of their body in the export,
because a mesh 0.1 mm thick falls between the grid lines: the display's metal layer, the cables,
the battery's wires, its protection board and the USB flex. A conductor reaches the board through a
metal block in the place of its connector; the USB flex through its link at J3. The grid puts
each sheet on its nearest line, so a gap narrower than a cell closes; the cables under the board
lie a cell under its ground.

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
    # flex: the backlight's LED strip and tail, metal and joined to the board at J6; foil: and a metal reflector.
    "backlight": ("flex", ("off", "flex", "foil")),
    # floating: the cell and its protection board; leads: joined to the board by its wires.
    "battery": ("loop", ("off", "floating", "leads", "loop")),
    "metal": ("on", ("off", "on")),                         # housing screws, inserts, springs, retaining rings
    # H1/H2 are absent from the export. Try floating heads on either side of the board.
    "board_screws": ("front", ("off", "front", "back")),
    # The USB board with its socket, screws and flex. bare: no copper but a
    # ground track from the drawn path's flex to the socket's shell; ground: poured, and tied to
    # its screws.
    "usb": ("ground", ("off", "bare", "ground")),
    # larger: wider by USB_GROWN on each side. Inwards the battery's protection board leaves no room.
    "usb_size": ("today", ("today", "larger")),
    # How the flex joins the USB board to the main board at J3. coils: through the parts the
    # owner chose, a coil in VBUS and in GND and a common-mode choke on D+ and D-, on the corner
    # path at J3's ground lands, ahead of its 0 ohm part; metal: plain wires, as drawn, on the
    # corner path the ground through its 0 ohm part; loose: not at all; port: a second port, so
    # that any link comes by calculation (`gnss_copper.py --usb-link`).
    "link": ("metal", ("metal", "coils", "loose", "port")),
    # The flex from the USB board to J3. on: lying on the battery; spaced: on a foam spacer of
    # SPACER mm over the battery's foil, taken as air; off: left out, the USB board hangs free.
    # The corner path keeps its own heights: on and spaced draw it alike.
    "flex": ("on", ("off", "spaced", "on")),
    # Its way from the USB board to J3. drawn: as the assembly draws it, under the GNSS
    # antenna's legs, then onto the battery; left: from the USB board's left end straight north,
    # left of the antenna's ground leg and under the board's corner ground, then west onto the
    # battery; corner: J3 in the board's lower left corner, opening south, and a straight flex
    # folded in an S from a tab of the USB board up into J3, beside the battery.
    "path": ("corner", ("drawn", "left", "corner")),
    # A USB cable in the socket: a wire on its shell, straight out of the USB end and through
    # the edge of the model, as a long cable whose far end returns nothing.
    "cable": ("off", ("off", "on")),
    # The long copper antenna's copper over the USB socket: joined to nothing, gone, or tied to
    # the main ground by a strip on the back layer under the trace. Other antennas have none.
    "patch": ("off", ("floating", "off", "tied")),
    "mount": ("none", ("none", "plastic", "metal")),        # the holder on the bike; metal comes with a handlebar
    "hand": ("off", ("off", "on")),
    "fr4": ("mid", ("low", "mid", "high")),                 # the main board's laminate
}

# Relative permittivity and loss tangent.
PLASTIC = {"low": (2.6, 0.005), "mid": (3.2, 0.012), "high": (4.0, 0.02)}      # PP and ABS to filled PA
COVER = {"low": (6.0, 0.005), "mid": (7.0, 0.01), "high": (7.8, 0.02)}        # plain and hardened glass
FR4 = {"low": (4.0, 0.015), "mid": (4.2, 0.02), "high": (4.4, 0.025)}
LCD_GLASS = (5.5, 0.005)        # display glass, free of alkali
FILM = (3.0, 0.01)              # polarizers, light guide, sheets, tape, rubber
HAND = (40.0, 1.0)              # permittivity and conductivity (S/m): skin, muscle and bone together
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
UNDER = -5.85                   # the cables under the board and the flex's tail in J3 share one height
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
]
# J6, where the tail meets the board: the track from its 5 V pad to the nearest capacitor and the
# two pads over the plane, estimated until they are routed. The strip and its tail are a quarter
# wave long near L1: a plain metal joint here would tune them to it.
J6_AT = (-9.7, -9.45, UNDER, -6.3, -5.4, BACK)
J6 = {"R": 1000.0, "L": 4e-9, "C": 3e-12}
REFLECTOR = (-16.9, -16.83, -1.2, 16.9, 28.92, -1.2)
BATTERY = [
    (-9.7, -22.1, -11.3, -5.7, -19.5, -11.3),               # the cell's tabs into the pouch
    (5.3, -22.1, -11.3, 9.3, -19.5, -11.3),
    (-15.0, -24.0, -11.3, 15.0, -20.4, -11.3),              # the protection board
]
# The battery's wires to its plug J4 on the back, above the ground edge.
BATTERY_LEADS = [
    (-12.5, -20.5, -11.3, -12.5, -20.5, -7.5),
    (-12.5, -20.5, -7.5, 7.25, -20.5, -7.5),                # along the lower end of the cell, over ground
    (7.25, -20.5, -7.5, 7.25, -15.4, -7.5),
    (7.25, -15.4, -7.5, 7.25, -15.4, BACK),                 # the plug in J4
]
# Common-mode approximation of the two provisional harness wires as one stepped line.
# The export ends above the PCM. Extend it to the PCM and J4 to close the return path.
LOOP = [(-3.7, -22.5, -11.3), (-3.7, -22.5, -8.45), (-3.7, -4.0, -8.45),
        (12.5, -4.0, -8.45), (12.5, -9.0, -8.45), (9.5, -9.0, -8.45),
        (9.5, -9.0, -7.5), (7.25, -9.0, -7.5), (7.25, -12.0, -7.5),
        (7.25, -12.0, -6.25), (7.25, -15.4, -6.25), (7.25, -15.4, BACK)]
SHELL = (-5.0, -33.7, -10.95, 5.0, -25.94, -5.74)          # the socket's shell, on the USB board's ground
# The flex from the USB board's lands to J3 on the back of the main board. Its four wires and the
# USB board's ground on its other face are one sheet 3.5 mm wide, as the antenna sees them. Its
# centre line runs north from the lands, turns 45° right and runs diagonally, turns 135° left
# onto the battery and runs west, folds up under the board and runs east into J3. Its climb from
# the USB board onto the battery is one step at RISE_Y; FOLD_X makes the fold as long as its arc.
FLEX_HALF = 1.75
RISE_Y = -22.8
FOLD_X = -16.78
FLEX_Y = -17.9                  # the run over the battery and the tail in J3
# The left path's north run: its edge a cell clear of the battery's wire at x -12.5. The USB board
# ends at x -14.0, so the run starts with only its east 0.95 mm on the board.
LEFT_X = -14.8
# J3, of plastic (LCP), and its contacts between the flex's tail and the board, where the flex's
# ground joins the board, by path. On the drawn and the left path the coils sit on the front
# beside J3; the few millimetres from the contacts to them are left out.
J3_BODY = {"drawn": (-14.35, -20.4, -6.39, -10.55, -15.4, BACK), "corner": (-17.81, -25.69, -6.44, -12.81, -22.79, -5.48)}
LINK = {"drawn": (-11.85, -19.4, -11.35, -16.4), "corner": (-16.71, -23.09, -15.91, -22.29)}
J3_BODY["left"], LINK["left"] = J3_BODY["drawn"], LINK["drawn"]
LCP = (3.5, 0.003)
# The corner path. The flex's edges, on the USB board's tab.
CORNER_X = (-17.06, -13.56)
# The S with the board folded down, as the grid holds it: three arms joined by square bends,
# where the drawn bends have a radius of 1.1 mm, two cells. The lower arm lies on the tab from
# the flex's end and runs north past the tab's edge; the middle one runs back south, at its
# mean height, to the housing wall; the upper one runs north into J3, a cell under the board,
# to the flex's tip. J3's ground contacts run on from the tip under their lands.
CORNER_END, CORNER_TIP = -27.30, -23.39
CORNER_BENDS = (-22.72, -27.89)     # y of the northern and the southern bend
CORNER_MID = -8.16
# From J3's ground lands a track runs north on the back layer to the 0 ohm part L102, whose far
# pad lies in the back pour. Around the lands, the track and L102's near pad the back layer has
# no pour, and the ground plane In6 lies PLANE mm over them. (x0, y0, x1, y1), as the board draws
# them: the lands, the track, the near pad.
CORNER_BACK = [LINK["corner"], (-16.21, -22.39, -15.91, -20.84), (-16.78, -21.28, -15.84, -20.40)]
CORNER_PART = (-16.71, -20.85, -15.91, -19.25)  # L102, 0603: the current runs down its ends and along its top
CORNER_BARE = (-17.3, -23.3, -13.7, -20.1)
PLANE = 0.0994
# The flex lies on the battery with about 0.12 mm of polyimide and tape between its copper and the
# pouch's foil. The grid cannot hold that gap: the flex lies a cell higher, over a filler of the
# same capacitance.
ON_BATTERY = 0.12
SPACER = 1.0
CELL = 0.5                      # the thinnest cell between the device's lines
# The chosen parts (Coilcraft 0603DC-47N twice, Wuerth 744233900) side by side, as one resistor,
# coil and capacitor fitted over 1.1 to 1.7 GHz; at 2.4 GHz the fit is about 10 % off.
COILS = {"R": 600.0, "L": 19e-9, "C": 0.22e-12}
USB_GROWN = 3.0                 # mm the larger USB board grows left and right, above the housing screws
USB_TRACK = (-10.65, -27.6, -10.48, -5.0, -27.6, -10.48)    # ground from the flex's GND land to the shell
CABLE_RADIUS = 1.5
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
        if name not in OPTIONS:
            raise SystemExit(f"no device option {name}: {', '.join(OPTIONS)}")
        if value not in OPTIONS[name][1]:
            raise SystemExit(f"{name} is one of {', '.join(OPTIONS[name][1])}, not {value}")
        chosen[name] = value
    if chosen["usb"] == "bare" and chosen["path"] != "drawn":
        raise SystemExit("usb=bare has its ground track for the drawn path only")
    return chosen


def describe(chosen):
    if chosen == options("none"):
        return "none"
    defaults = options("all")
    return ", ".join(f"{k}={v}" for k, v in chosen.items() if v != defaults.get(k)) or "all"


def _manifest():
    with open(os.path.join(EXPORT, "manifest.json")) as f:
        return {body["name"]: body for body in json.load(f)["bodies"]}


def _solid(material, path, priority):
    """Adds the body of a binary STL file. CSXCAD fills a body only if each edge joins two faces,
    and leaves an open one out without a word; the export has seams whose sides lie nanometres
    apart, so the corners are welded to a micron first."""
    with open(path, "rb") as f:
        data = f.read()
    facets = np.frombuffer(data, np.dtype([("normal", "<3f4"), ("corners", "<9f4"), ("attribute", "<u2")]),
                           int.from_bytes(data[80:84], "little"), 84)
    points, corners = np.unique(np.round(facets["corners"].reshape(-1, 3).astype(float), 3) + 0.0,
                                axis=0, return_inverse=True)
    body = material.AddPolyhedron(priority=priority)
    for point in points:
        body.AddVertex(*point)
    for face in corners.reshape(-1, 3):
        if len(set(face)) == 3:
            body.AddFace(list(face))
    body.Update()
    if body.GetDimension() != 3:
        raise ValueError(f"{path} is not a closed body")


def _dielectric(csx, name, eps_tan, f_ref):
    return common.lossy(csx, name, *eps_tan, f_ref)


def _boxes(material, boxes, back, front, priority):
    faces = {BACK: back, FRONT: front}
    for x0, y0, z0, x1, y1, z1 in boxes:
        material.AddBox([x0, y0, faces.get(z0, z0)], [x1, y1, faces.get(z1, z1)], priority=priority)


def _arc(cx, cy, r, a0, a1, n):
    a = np.radians(np.linspace(a0, a1, n))
    return list(zip(cx + r * np.cos(a), cy + r * np.sin(a)))


def _flex_outline(path):
    """The flex's outline in the plane, from the USB board's lands to the fold."""
    if path == "drawn":
        line = [(-12.0, -29.0), *_arc(-10.4, -25.8, 1.6, 180, 135, 4), *_arc(-9.41, FLEX_Y - 2.0, 2.0, -45, 90, 10)]
    else:
        line = [(LEFT_X, -29.0), *_arc(LEFT_X - 1.9, FLEX_Y - 1.9, 1.9, 0, 90, 8)]
    line = np.array([*line, (FOLD_X, FLEX_Y)])
    d = np.gradient(line, axis=0)
    side = np.c_[-d[:, 1], d[:, 0]] * FLEX_HALF / np.hypot(d[:, 0], d[:, 1])[:, None]
    return np.r_[line + side, (line - side)[::-1]]


def _clip(outline, at, above, axis=1):
    """The part of an outline above or below the line at `at` (a y line, or with axis=0 an x line)."""
    out = []
    for a, b in zip(outline, np.roll(outline, -1, axis=0)):
        if (a[axis] >= at) == above:
            out.append(a)
        if (a[axis] >= at) != (b[axis] >= at):
            out.append(a + (b - a) * (at - a[axis]) / (b[axis] - a[axis]))
    return np.array(out)


def add(csx, chosen, f_ref, back, front):
    """Puts the device's bodies into a model and returns grid lines (xs, ys, zs) at their faces.
    The lines of every body of the export come back whatever is chosen, so that the variants
    share one grid; the cable, the larger USB board, the holder, the handlebar and the hand add
    theirs only when present."""
    bodies = _manifest()
    lines = [[], [], []]
    # The flex's levels: a line just inside the top of the USB board's metal and of the battery's
    # puts the flex on the first and keeps it a cell off the second.
    usb_top = bodies["usb_board_bare"]["max"][2] - 0.02
    pouch_top = bodies["battery_cell_pouch_body"]["max"][2] - 0.02
    on_battery = pouch_top + CELL
    level = on_battery if chosen["flex"] == "on" else pouch_top + SPACER
    rises = {}
    for path in ("drawn", "left"):
        low = _clip(_flex_outline(path), RISE_Y, False)
        rises[path] = low[np.isclose(low[:, 1], RISE_Y), 0]
    lx0, ly0, lx1, ly1 = LINK[chosen["path"]]
    link = (lx0, ly0, UNDER, lx1, ly1, BACK)
    (cx0, cx1), (north, south), (gx0, _, gx1, gy1) = CORNER_X, CORNER_BENDS, LINK["corner"]
    s = [(CORNER_END, usb_top), (north, usb_top), (north, CORNER_MID), (south, CORNER_MID), (south, UNDER), (CORNER_TIP, UNDER)]
    s_fold = [(cx0, min(ya, yb), min(za, zb), cx1, max(ya, yb), max(za, zb)) for (ya, za), (yb, zb) in zip(s, s[1:])]
    s_fold.append((gx0, CORNER_TIP, UNDER, gx1, gy1, UNDER))
    px0, py0, px1, py1 = CORNER_PART
    part = [(px0, py0, UNDER, px1, py0, BACK), (px0, py0, UNDER, px1, py1, UNDER), (px0, py1, UNDER, px1, py1, BACK)]
    corner = chosen["path"] == "corner"
    if corner:
        flex = s_fold
    else:
        outline = _flex_outline(chosen["path"])
        low, high = _clip(outline, RISE_Y, False), _clip(outline, RISE_Y, True)
        rise = rises[chosen["path"]]
        across = (FLEX_Y - FLEX_HALF, FLEX_Y + FLEX_HALF)
        flex = [(rise.min(), RISE_Y, usb_top, rise.max(), RISE_Y, level),
                (FOLD_X, across[0], level, FOLD_X, across[1], UNDER),
                (FOLD_X, across[0], UNDER, lx1, across[1], UNDER)]

    def stl(material, names, priority):
        for name in names:
            _solid(material, os.path.join(EXPORT, bodies[name]["file"]), priority)

    for body in bodies.values():
        for axis in range(3):
            lines[axis] += [body["min"][axis], body["max"][axis]]
    # A grid line through the middle of each small metal part keeps it whole on the grid.
    for name in METAL + USB + ["usb_board_bare"]:
        lo, hi = np.array(bodies[name]["min"]), np.array(bodies[name]["max"])
        for axis in range(3):
            lines[axis].append(float((lo[axis] + hi[axis]) / 2))
    leads = BATTERY_LEADS
    if chosen["battery"] == "loop":
        leads = [a + b for a, b in zip(LOOP, LOOP[1:])]
    # Every path's lines, so that the paths share one grid.
    for x0, y0, z0, x1, y1, z1 in (DISPLAY_CABLE + BACKLIGHT + [J6_AT, REFLECTOR] + BATTERY + leads + [SHELL, USB_TRACK]
                                   + [*J3_BODY.values()] + flex + s_fold + part):
        lines[0] += [x0, x1]
        lines[1] += [y0, y1]
        lines[2] += [z for z in (z0, z1) if z not in (BACK, FRONT)]
    for rise in rises.values():
        lines[0] += [rise.min(), rise.max()]
    for x0, y0, x1, y1 in [*LAYER.values(), *LINK.values(), CORNER_BARE, *CORNER_BACK]:
        lines[0] += [x0, x1]
        lines[1] += [y0, y1]
    lines[2].append(DISPLAY_Z)
    # The plane over the corner path's track lies closer to the back than a cell: its line and the
    # back's go into the grid as they are, where the mesh keeps them.
    csx.GetGrid().AddLine("z", [back, back + PLANE])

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
        x0, y0, z0, x1, y1, _ = J6_AT
        csx.AddLumpedElement("backlight joint", ny="z", caps=True, **J6).AddBox([x0, y0, z0], [x1, y1, back], priority=METAL_OVER)
    if chosen["battery"] != "off":
        stl(metal, ["battery_cell_pouch_body"], METAL_OVER)
        stl(_dielectric(csx, "tape", FILM, f_ref), ["battery_kapton_tape"], -3)
        _boxes(metal, BATTERY + (leads if chosen["battery"] != "floating" else []), back, front, METAL_OVER)
    if chosen["board_screws"] != "off":
        # Sensitivity case only. The head radius comes from the H2 mechanical envelope.
        face, end = (front, front + 1.0) if chosen["board_screws"] == "front" else (back, back - 1.0)
        for x in (-18.05721, 18.05721):
            y = -30.70096
            metal.AddCylinder([x, y, back], [x, y, front], 0.8, priority=METAL_OVER)
            metal.AddCylinder([x, y, face], [x, y, end], 2.2, priority=METAL_OVER)
            lines[0].append(x)
            lines[1].append(y)
        lines[2].append(end)
    if chosen["metal"] == "on":
        stl(metal, METAL, METAL_OVER)
        for name in SPRINGS:
            (x0, y0, z0), (x1, y1, z1) = bodies[name]["min"], bodies[name]["max"]
            metal.AddCylinder([x0, (y0 + y1) / 2, (z0 + z1) / 2], [x1, (y0 + y1) / 2, (z0 + z1) / 2], (y1 - y0) / 2, priority=METAL_OVER)
    if chosen["usb"] != "off":
        stl(metal, USB, METAL_OVER)
        _boxes(metal, [SHELL], back, front, METAL_OVER)
        _boxes(_dielectric(csx, "J3", LCP, f_ref), [J3_BODY[chosen["path"]]], back, front, -2)
        if chosen["cable"] == "on":
            x0, y0, z0, x1, _, z1 = SHELL
            x, z = (x0 + x1) / 2, (z0 + z1) / 2
            metal.AddCylinder([x, y0, z], [x, -1e4, z], CABLE_RADIUS, priority=METAL_OVER)
            lines[0] += [x - CABLE_RADIUS, x + CABLE_RADIUS]
            lines[2] += [z - CABLE_RADIUS, z + CABLE_RADIUS]
        board = metal if chosen["usb"] == "ground" else _dielectric(csx, "usb board", FR4["mid"], f_ref)
        on_board = METAL_OVER if board is metal else -2
        stl(board, ["usb_board_bare"], on_board)
        if chosen["usb"] == "bare":
            _boxes(metal, [USB_TRACK], back, front, METAL_OVER)
        (x0, _, z0), (x1, y1, z1) = bodies["usb_board_bare"]["min"], bodies["usb_board_bare"]["max"]
        if chosen["usb_size"] == "larger":
            y0 = bodies["housing_screw3"]["max"][1]
            for gx0, gx1 in ((x0 - USB_GROWN, x0), (x1, x1 + USB_GROWN)):
                board.AddBox([gx0, y0, z0], [gx1, y1, z1], priority=on_board)
            lines[0] += [x0 - USB_GROWN, x1 + USB_GROWN]
            lines[1].append(y0)
        if corner:
            stl(board, ["usb_board_tab"], on_board)
            # The main board around J3: its bare back layer lies over the board's pours (3) and
            # under its openings (5).
            x0, y0, x1, y1 = CORNER_BARE
            _dielectric(csx, "bare back layer", FR4[chosen["fr4"]], f_ref).AddBox([x0, y0, back], [x1, y1, back + PLANE], priority=4)
            metal.AddBox([x0, y0, back + PLANE], [x1, y1, back + PLANE], priority=METAL_OVER)
            _boxes(metal, [(x0, y0, BACK, x1, y1, BACK) for x0, y0, x1, y1 in CORNER_BACK] + part, back, front, METAL_OVER)
    if chosen["usb"] != "off" and chosen["flex"] != "off":
        _boxes(metal, flex, back, front, METAL_OVER)
        if not corner:
            metal.AddPolygon(low.T, "z", usb_top, priority=METAL_OVER)
            metal.AddPolygon(high.T, "z", level, priority=METAL_OVER)
        if chosen["link"] == "metal":
            _boxes(metal, [link], back, front, METAL_OVER)
        elif chosen["link"] == "coils":
            x0, y0, z0, x1, y1, _ = link
            csx.AddLumpedElement("usb link", ny="z", caps=True, **COILS).AddBox([x0, y0, z0], [x1, y1, back], priority=METAL_OVER)
        if chosen["battery"] != "off" and chosen["flex"] == "on" and not corner:
            (px0, py0, _), (px1, py1, _) = bodies["battery_cell_pouch_body"]["min"], bodies["battery_cell_pouch_body"]["max"]
            over = high
            for at, above, axis in ((px0, True, 0), (px1, False, 0), (py0, True, 1), (py1, False, 1)):
                over = _clip(over, at, above, axis)
            filler = _dielectric(csx, "flex on the battery", (FILM[0] * CELL / ON_BATTERY, FILM[1]), f_ref)
            common.slab(filler, over, pouch_top, on_battery, priority=-1)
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

    # The service loop snaps to the existing line one cell above the pouch.
    fixed = [[], [], [usb_top, pouch_top, on_battery, pouch_top + SPACER, BATTERY_LEADS[1][2], CORNER_MID, UNDER]]
    thinned = []
    for axis, keep_here in zip(lines, fixed):
        keep = []
        for line in sorted(line for line in axis if all(abs(line - f) >= CELL for f in keep_here)):
            if not keep or line - keep[-1] >= CELL:
                keep.append(line)
        thinned.append(sorted(keep + keep_here))
    return thinned
