"""A two-band GNSS antenna of plain copper on a plain, bare board of the main board's size.

The board is a rectangle of 42.2 x 67.2 mm with the main board's thickness and material, and
ground on all layers except a cleared part of its bottom strip. The antenna is one trace on the
front layer there, with a leg to the ground edge and a feed beside it. Its copper stays inside
the real board: `outside` checks it against the outline of the KiCad file and the board screws.

Three layouts:
- corner: the trace is folded into the bottom right corner, the part of the strip that is free
  on the board as it is.
- long: the trace starts in the left corner below the flex connector, passes the USB socket on
  its inner side and ends in the right corner. The flex connector sits on the back above the
  strip, the GNSS module leaves the strip, and the copper over the socket becomes an island.
- long-right: the same trace with its legs in the right corner, away from the flex under the
  left corner; the ground reaches down to them there, and the open end lies in the left corner.

An efficiency is the share of the power sent to the antenna that leaves the board as radiation.
It is given without tuning parts, with the best parts that lose nothing, and with the best parts
of a real quality, in four tuning places at the feed and picked for both bands together.

`--usb-link` adds a rough stand-in for the USB board under the strip: a metal sheet with the
socket's shell on it. Where the flex lands, a second port joins it to the main ground, and the
wires of the flex are added by calculation, side by side, each with its part (`wire_ohm`).
`--reuse` tries other wires on the saved fields.

`--device` puts the device around the board (`device.py`). The board then has the real outline,
its openings and metal parts, with the layout's ground cut to the outline, and its material
comes from the device's `fr4` option. With `link=port` the flex's link at J3 is the second port,
and `--usb-link` names its wires.
"""

import argparse

import numpy as np

import common
import device
import main_board as mb
from board import Board, clipped

# Millimetres, in the coordinates of main_board.py: the origin at the centre of the board.
BOARD = (-21.1, -33.6, 21.1, 33.6)
DISPLAY_Y = -18.5                   # ground edge at the lower edge of the display
SLOT_Y = -21.5                      # ground edge below the slots of the display cables
CLEAR_X = 5.0                       # the corner layout clears right of this, beside the USB socket
SOCKET = (-5.0, 5.0, -26.0)         # the long layout keeps copper over the socket: x0, x1, top
EDGE_GAP = 0.4                      # copper stays this far inside the real board edge
PATCH_TIE = 1.0                     # width of the back-layer strip that ties the copper over the socket
SCREWS = ((18.06, -30.7), (-18.06, -30.7))
SCREW_GAP = 2.6                     # no copper within this radius of a board screw
COPPER_MM, COPPER_S_M = 0.035, 5.8e7  # the outer copper: thickness, and the conductivity of pure, smooth copper
# Quality of the tuning parts near 1.4 GHz: wire-wound 0402 coils and C0G capacitors, chosen
# from typical data sheet values, not measured.
COIL_Q, CAP_Q = 60.0, 250.0

# The USB board and the shell of its socket, from the enclosure export: outline, height of the
# board's upper face, outline of the shell and height of its top, and where the flex lands.
USB_BOARD, USB_Z = (-14.0, -33.6, 10.0, -24.95), mb.BACK - 5.13
SHELL, SHELL_Z = (-4.47, -33.6, 4.47, -26.3), mb.BACK - 1.0
FLEX = (-14.0, -26.0, -12.5, -24.95)

F_LO, F_HI = 1.0e9, 1.8e9
FREQS = np.linspace(F_LO, F_HI, 161)
# Where the radiated power is taken: every 25 MHz, and closer in and beside the two bands.
RADIATED = np.unique(np.concatenate([np.arange(20, 141, 5), [33, 35, 38, 112, 115, 118, 121]]))


def outside(boxes, outline, ground):
    """Points on the edges of `boxes` that lie off the real board, too near its edge or a board
    screw, or inside the ground. It knows neither the slots of the board nor the housing screws."""
    edges = np.array(list(zip(outline, outline[1:] + outline[:1])))
    a, b = edges[:, 0], edges[:, 1]
    out = []
    for x0, y0, x1, y1 in boxes:
        xs, ys = np.linspace(x0, x1, int((x1 - x0) / 0.25) + 2), np.linspace(y0, y1, int((y1 - y0) / 0.25) + 2)
        for p in np.array([(x, y) for x in xs for y in (y0, y1)] + [(x, y) for y in ys for x in (x0, x1)]):
            # Inside the outline: a ray to the right crosses it an odd number of times.
            cross = ((a[:, 1] > p[1]) != (b[:, 1] > p[1])) & (
                p[0] < a[:, 0] + (p[1] - a[:, 1]) * (b[:, 0] - a[:, 0]) / (b[:, 1] - a[:, 1] + 1e-12))
            along = np.clip(((p - a) * (b - a)).sum(axis=1) / ((b - a) ** 2).sum(axis=1), 0, 1)
            to_edge = np.hypot(*(p - a - along[:, None] * (b - a)).T).min()
            if (cross.sum() % 2 == 0 or to_edge < EDGE_GAP - 1e-6
                    or any(np.hypot(p[0] - sx, p[1] - sy) < SCREW_GAP for sx, sy in SCREWS)
                    or any(gx0 + 1e-6 < p[0] < gx1 - 1e-6 and gy0 + 1e-6 < p[1] < gy1 - 1e-6 for gx0, gy0, gx1, gy1 in ground)):
                out.append((float(p[0]), float(p[1])))
    return out


def trace(points, width, trim):
    """The boxes (x0, y0, x1, y1) of a trace along `points`, with `trim` mm cut off its end."""
    points = list(points)
    while trim > 0:
        (ax, ay), (bx, by) = points[-2:]
        step = abs(bx - ax) + abs(by - ay)
        points[-1:] = [] if step <= trim else [(bx + (ax - bx) * trim / step, by + (ay - by) * trim / step)]
        trim -= step
    half = width / 2
    return [(min(ax, bx) - half, min(ay, by) - half, max(ax, bx) + half, max(ay, by) + half)
            for (ax, ay), (bx, by) in zip(points, points[1:])]


def corner(outline, trim=5.6, rows=6, pitch=1.45, width=0.75, feed=9.5):
    """The trace runs to and fro through the corner, each row as far right as the real board
    allows."""
    x0, y0, x1, y1 = BOARD
    ground = [(x0, DISPLAY_Y, x1, y1), (x0, y0, CLEAR_X, DISPLAY_Y)]
    half, left, top = width / 2, CLEAR_X + 1.0, DISPLAY_Y - 1.8
    ys = [top - i * pitch for i in range(rows)]
    reach = []
    for y in ys:
        x = left + 2
        while not outside([(x, y - half, x + 0.1 + half, y + half)], outline, ground):
            x += 0.1
        reach.append(x)
    points = [(left, top)]
    for i, y in enumerate(ys):
        points += [(points[-1][0], y), (min(reach[i], reach[min(i + 1, rows - 1)]) if i % 2 == 0 else left, y)]
    return dict(ground=ground, edge=DISPLAY_Y, fine_x=CLEAR_X, arm=trace(points[1:], width, trim), blocks=mb.BLOCKS,
                ground_leg=(left - 0.5, top, left + 0.5, DISPLAY_Y), feed_leg=(feed - 0.4, top, feed + 0.4, DISPLAY_Y))


def long(outline, width=1.0, legs="left"):
    """The trace runs along the lower edge of the strip and steps up to pass the socket."""
    x0, y0, x1, y1 = BOARD
    sx0, sx1, s_top = SOCKET
    patch = (sx0, y0, sx1, s_top)
    ground = [(x0, DISPLAY_Y, x1, y1), (x0, SLOT_Y, CLEAR_X, DISPLAY_Y), patch,
              (x0, s_top, -12.5, SLOT_Y)]    # the last: the corner left of the antenna, poured as on the board
    low, cross = -28.9, -23.8
    points = [(-11.3, low), (sx0 - 1.3, low), (sx0 - 1.3, cross), (sx1 + 1.3, cross), (sx1 + 1.3, low), (15.2, low)]
    if legs == "left":
        leg, feed = -11.3, -8.3
        points.append((15.2, low + 5.0))
    else:
        leg, feed = 15.2, 12.2
        ground.append((CLEAR_X, SLOT_Y, x1, DISPLAY_Y))
    return dict(ground=ground, patch=patch, edge=SLOT_Y, fine_x=x0, arm=trace(points, width, 0.0), blocks=mb.BLOCKS,
                ground_leg=(leg - 0.5, low, leg + 0.5, SLOT_Y), feed_leg=(feed - 0.4, low, feed + 0.4, SLOT_Y))


LAYOUTS = {"corner": corner, "long": long, "long-right": lambda outline: long(outline, legs="right")}


def build(fine, eps_r, layout, active=0, copper_s_m=COPPER_S_M, usb=False, pcb=None, chosen=None):
    """Port 1 is the feed. `usb` adds the stand-in for the USB board, and port 2 between it and
    the main ground where the flex lands; `active` (0 or 1) is the driven port. `copper_s_m`
    gives the antenna trace the loss of copper of that conductivity; 0 leaves it without loss.
    The ground has no loss. `chosen` puts the device around the real board `pcb`."""
    fdtd, csx = common.new_model(F_LO, F_HI)
    x0, y0, x1, y1 = BOARD
    edge = layout["edge"]
    # All layers are poured with the same shape and joined by vias: blocks of metal.
    if chosen is None:
        fr4 = common.lossy(csx, "fr4", eps_r, mb.FR4_LOSS, 1.4e9)
        fr4.AddBox([x0, y0, mb.BACK], [x1, y1, mb.FRONT], priority=1)
        ground = csx.AddMetal("ground")
        for gx0, gy0, gx1, gy1 in layout["ground"]:
            ground.AddBox([gx0, gy0, mb.BACK], [gx1, gy1, mb.FRONT], priority=10)
    else:
        patch = layout.get("patch")
        rects = [rect for rect in layout["ground"] if not (rect == patch and chosen["patch"] == "off")]
        shapes = [shape for rect in rects if (shape := clipped(pcb.outline, *rect))]
        ground, hull = mb.bare_board(csx, pcb, 1.4e9, fr4=mb.laminate(chosen), plain=shapes, blocks=layout["blocks"])
        if patch and chosen["patch"] == "tied":
            ground.AddBox([-PATCH_TIE / 2, patch[3], mb.BACK], [PATCH_TIE / 2, edge, mb.BACK], priority=3)

    # The feed port fills one cell between the ground edge and the start of the feed leg. The
    # leg to ground reaches a cell into the ground, which keeps its end off the port's lines.
    fx0, fy0, fx1, fy1 = layout["feed_leg"]
    gx0, gy0, gx1, gy1 = layout["ground_leg"]
    metal = (csx.AddConductingSheet("antenna", conductivity=copper_s_m, thickness=COPPER_MM * 1e-3)
             if copper_s_m else csx.AddMetal("antenna"))
    for bx0, by0, bx1, by1 in [*layout["arm"], (gx0, gy0, gx1, edge + fine), (fx0, fy0, fx1, edge - 2 * fine / 3)]:
        metal.AddBox([bx0, by0, mb.FRONT], [bx1, by1, mb.FRONT], priority=10)
    ports = [fdtd.AddLumpedPort(1, common.Z0, [fx0, edge - fine, mb.FRONT], [fx1, edge, mb.FRONT],
                                "y", float(active == 0), priority=5)]

    x_lines, z_lines = [x0], [mb.BACK]
    if chosen is not None and chosen["link"] == "port":
        lx0, ly0, lx1, ly1 = device.LINK
        ports.append(fdtd.AddLumpedPort(2, common.Z0, [lx0, ly0, device.UNDER], [lx1, ly1, mb.BACK], "z", float(active == 1), priority=5))
    elif usb:
        metal_usb = csx.AddMetal("usb")
        metal_usb.AddBox([USB_BOARD[0], USB_BOARD[1], USB_Z], [USB_BOARD[2], USB_BOARD[3], USB_Z], priority=10)
        metal_usb.AddBox([SHELL[0], SHELL[1], USB_Z], [SHELL[2], SHELL[3], SHELL_Z], priority=10)
        # A post stands on the USB board where the flex lands; the port fills the gap above it.
        gap = mb.BACK - 0.6
        metal_usb.AddBox([FLEX[0], FLEX[1], USB_Z], [FLEX[2], FLEX[3], gap], priority=10)
        ports.append(fdtd.AddLumpedPort(2, common.Z0, [FLEX[0], FLEX[1], gap], [FLEX[2], FLEX[3], mb.BACK],
                                        "z", float(active == 1), priority=5))
        x_lines += [FLEX[0], FLEX[2], USB_BOARD[2]]
        z_lines += [USB_Z, SHELL_Z, gap]

    common.mesh(fdtd, csx, F_LO, F_HI, metal, fine,
                fine_lines=([layout["fine_x"], x1], [y0, edge, DISPLAY_Y],
                            [mb.FRONT - 2 * fine, mb.FRONT - fine, mb.FRONT, mb.FRONT + fine, mb.FRONT + 2 * fine]),
                hull_lines=(x_lines, [y1], z_lines) if chosen is None else mb.with_device(csx, chosen, 1.4e9, hull),
                mid=2.0)
    return fdtd, ports


def from_curve(ohm_12, ohm_16, x_over_r):
    """A part with ferrite, as its data sheet draws it: ohm at 1.2 and 1.6 GHz, and how many
    times its reactance is its resistance."""
    return lambda freqs: np.interp(freqs, [1.2e9, 1.6e9], [ohm_12, ohm_16]) * (1 + 1j * x_over_r) / np.hypot(1, x_over_r)


def coil(henry, resonance_hz, quality):
    """A coil without ferrite, with its self-resonance."""
    def ohm(freqs):
        w = 2 * np.pi * freqs
        return 1 / (1 / (w * henry * (1 / quality + 1j)) + 1j * w / ((2 * np.pi * resonance_hz) ** 2 * henry))
    return ohm


# Parts for a wire of the USB flex, read off data sheet curves, not measured. The sheets of the
# ferrite coil and the choke do not split the ohm into resistance and reactance: a guess.
FLEX_PARTS = {
    "bead": from_curve(265, 245, 0.2),           # Murata BLM18EG221SN1
    "ferrite-coil": from_curve(590, 670, 1.5),   # Murata LQW18CNR10
    "coil": coil(47e-9, 2.0e9, 55),              # Coilcraft 0603DC-47N
    "choke": from_curve(410, 480, 1.0),          # Wuerth 744233900 on the data pair, as one wire
}


def wire_ohm(wire, freqs):
    """One wire of the flex: a part of FLEX_PARTS, or a plain value: "600" is a resistor in ohm,
    "22nH" a coil of quality 50, "1pF" a capacitor."""
    w = 2 * np.pi * freqs
    if wire in FLEX_PARTS:
        return FLEX_PARTS[wire](freqs)
    if wire.endswith("nH"):
        return w * float(wire[:-2]) * 1e-9 * (1 / 50 + 1j)
    if wire.endswith("pF"):
        return -1j / (w * float(wire[:-2]) * 1e-12)
    return np.full(len(freqs), float(wire) + 0j)


def link_ohm(wires, freqs):
    """The wires of the flex side by side. ["metal"] is a plain metal link, ["loose"] none."""
    if wires == ["metal"]:
        return np.zeros(len(freqs), complex)
    if wires == ["loose"]:
        return np.full(len(freqs), np.inf + 0j)
    return 1 / sum(1 / wire_ohm(wire, freqs) for wire in wires)


def with_link(result, z_link):
    """A run with the USB board, seen from the feed with `z_link` (ohm at each frequency) in
    the link port: the reflection at the feed, and at `radiated_hz` the radiated share of the
    power sent in. What the link turns into heat is not radiated."""
    s, freqs = result["s"], result["freq_hz"]
    with np.errstate(invalid="ignore"):
        reflect = np.where(np.isinf(z_link), 1, (z_link - common.Z0) / (z_link + common.Z0))
    back = reflect * s[:, 1, 0] / (1 - s[:, 1, 1] * reflect)   # the wave the link returns into its port
    at = np.abs(freqs[:, None] - result["radiated_hz"]).argmin(axis=0)
    waves = np.stack([np.ones(len(at)), back[at]], axis=1)
    return s[:, 0, 0] + s[:, 0, 1] * back, np.real(np.einsum("fk,fkl,fl->f", waves.conj(), result["radiated"], waves))


def evaluate(result, wires=None):
    """Adds to a run: the share of the power the antenna takes that it radiates, and the
    efficiency without tuning parts, with the best parts that lose nothing and with the best
    real ones. `wires` (as for `link_ohm`) are the flex wires of a run with the USB board."""
    freqs = result["freq_hz"]
    at = np.abs(freqs[:, None] - result["radiated_hz"]).argmin(axis=0)
    if wires is None:
        s11, radiated = result["s"][:, 0, 0], np.real(result["radiated"][:, 0, 0])
    else:
        s11, radiated = with_link(result, link_ohm(wires, freqs))
    # The radiated share of what the antenna takes changes slowly with frequency.
    share = np.interp(freqs, result["radiated_hz"], radiated / (1 - np.abs(s11[at]) ** 2))
    z = common.Z0 * (1 + s11) / (1 - s11)
    bare = (z - common.Z0) / (z + common.Z0)
    ideal = mb.best_tuning(freqs, z, share)
    real = mb.best_tuning(freqs, z, share, COIL_Q, CAP_Q)
    ideal_s11, ideal_efficiency = mb.with_tuning(freqs, z, share, ideal)
    real_s11, real_efficiency = mb.with_tuning(freqs, z, share, real, COIL_Q, CAP_Q)
    result.update(z=z, bare_s11=bare, radiated_share=share, efficiency=(1 - np.abs(bare) ** 2) * share,
                  ideal_tuning=ideal, ideal_s11=ideal_s11, ideal_efficiency=ideal_efficiency,
                  real_tuning=real, real_s11=real_s11, real_efficiency=real_efficiency)
    for name, tuning in (("lossless", ideal), ("real", real)):
        print(f"best {name} tuning parts, from the antenna outwards:", ", ".join(f"{kind} {value:.2g}" for kind, value in tuning) or "none")
    for band, (lo, hi) in mb.GNSS_BANDS.items():
        pick = (freqs >= lo) & (freqs <= hi)
        print(f"{band}: {100 * result['efficiency'][pick].mean():.0f} % efficiency without tuning parts, "
              f"{100 * ideal_efficiency[pick].mean():.0f} % with the best lossless ones, {100 * real_efficiency[pick].mean():.0f} % with the best real ones; "
              f"the antenna takes {100 * (1 - np.abs(s11[pick]) ** 2).mean():.0f} % and radiates {100 * share[pick].mean():.0f} % of that")
    return result


def main():
    args = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    args.add_argument("--layout", choices=LAYOUTS, default="corner")
    args.add_argument("--fine", type=float, default=0.2, help="largest cell across the antenna, mm")
    args.add_argument("--eps", type=float, default=mb.FR4_EPS, help="permittivity of the board material")
    args.add_argument("--copper", type=float, default=COPPER_S_M, help="conductivity of the antenna trace, S/m; 0: no loss")
    args.add_argument("--usb-link", nargs="+", metavar="WIRE",
                      help="add the USB board; one word per flex wire: " + ", ".join(FLEX_PARTS)
                           + ', or a value like 600 (ohm), 22nH, 1pF; "metal" alone: a plain metal link; "loose" alone: none')
    args.add_argument("--device", type=device.options, help="put the device around the real board: none, all, name=value,...")
    args.add_argument("--reuse", action="store_true", help="no field run: evaluate an earlier run's file again")
    args.add_argument("--out", default="gnss_copper")
    args = args.parse_args()

    wires = args.usb_link
    if wires is not None:
        try:
            with np.errstate(all="ignore"):
                sound = wires == ["loose"] or np.isfinite(link_ohm(wires, FREQS)).all()
        except ValueError:
            sound = False
        if not sound:
            raise SystemExit(f"--usb-link {' '.join(wires)}: not a list of flex wires")
    if args.device and (wires is not None) != (args.device["link"] == "port"):
        raise SystemExit("--device brings its own USB board: --usb-link goes with link=port, and only with it")
    if args.device and args.device["link"] == "port" and "off" in (args.device["usb"], args.device["flex"]):
        raise SystemExit("link=port is a port at the end of the flex: it needs usb and flex")
    pcb = Board(mb.BOARD_FILE)
    outline = pcb.outline
    layout = LAYOUTS[args.layout](outline)
    wrong = outside([*layout["arm"], layout["ground_leg"], layout["feed_leg"]], outline, layout["ground"])
    if wrong:
        raise SystemExit(f"antenna copper outside the free part of the real board at {wrong}")
    if args.reuse:
        result = common.load_json(args.out + ".json")
        saved = (result.get("layout", "unknown"), result["s"].shape[1] == 2)
        if saved != (args.layout, wires is not None):
            raise SystemExit(f"{args.out}.json is a run of the layout {saved[0]} {'with' if saved[1] else 'without'} the USB board: "
                             "give the same --layout, and --usb-link for a run with the USB board and for no other")
    else:
        result = common.run(lambda active: build(args.fine, args.eps, layout, active, args.copper, wires is not None, pcb, args.device),
                            1 + (wires is not None), FREQS, radiated_hz=FREQS[RADIATED])
        result["layout"] = args.layout
        if args.device:
            result["device"] = args.device
    evaluate(result, wires)
    common.save_json(args.out + ".json", result)
    where = f"in the device: {device.describe(result['device'])}" if "device" in result else "on a plain board of 42.2 x 67.2 mm"
    common.plot(args.out + ".png", f"Copper GNSS antenna ({args.layout}) {where}",
                {"without tuning parts": (FREQS, common.db(result["bare_s11"])),
                 "with the best real tuning parts": (FREQS, common.db(result["real_s11"]))},
                {}, marks=[(*band, name) for name, band in mb.GNSS_BANDS.items()])
    common.report(result)


if __name__ == "__main__":
    main()
