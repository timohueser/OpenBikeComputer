"""A two-band GNSS antenna of plain copper on a plain, bare board of the main board's size.

The board is a rectangle of 42.2 x 67.2 mm with the main board's thickness and material, and
ground on all layers except a cleared part of its bottom strip. The antenna is one trace on the
front layer there, with a leg to the ground edge and a feed beside it. Its copper stays inside
the real board: `outside` checks it against the outline of the KiCad file and the board screws.

Two layouts:
- corner: the trace is folded into the bottom right corner, the part of the strip that is free
  on the board as it is.
- long: the trace starts in the left corner beside the flex connector, passes the USB socket on
  its inner side and ends in the right corner. The flex connector moves up and out, the GNSS
  module leaves the strip, and the copper over the socket becomes an island.

An efficiency is the share of the power sent to the antenna that leaves the board as radiation.
It is given without tuning parts, with the best parts that lose nothing, and with the best parts
of a real quality, in four tuning places at the feed and picked for both bands together.

`--usb-link` adds a rough stand-in for the USB board under the strip: a metal sheet with the
socket's shell on it. Where the flex lands, a second port joins it to the main ground, and the
part that sits there is added by calculation: a resistor, with a coil and a capacitor across it
if given. That is a ferrite bead, a coil or a tuned trap; several wires with a part each are
one part of their share. `--reuse` tries another part on the saved fields.

`--device` puts the device around the board (`device.py`). The board then has the real outline,
its openings and metal parts, with the layout's ground cut to the outline, and its material
comes from the device's `fr4` option.
"""

import argparse

import numpy as np

import common
import device
import main_board as mb
from board import Board, clip

# Millimetres, in the coordinates of main_board.py: the origin at the centre of the board.
BOARD = (-21.1, -33.6, 21.1, 33.6)
DISPLAY_Y = -18.5                   # ground edge at the lower edge of the display
SLOT_Y = -21.5                      # ground edge below the slots of the display cables
CLEAR_X = 5.0                       # the corner layout clears right of this, beside the USB socket
SOCKET = (-5.0, 5.0, -26.0)         # the long layout keeps copper over the socket: x0, x1, top
EDGE_GAP = 0.4                      # copper stays this far inside the real board edge
SCREWS = ((18.06, -30.7), (-18.06, -30.7))
SCREW_GAP = 2.6                     # no copper within this radius of a board screw
COPPER_MM = 0.035                   # thickness of the outer copper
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
# Where the radiated power is taken: every 25 MHz, and closer inside the two bands.
RADIATED = np.unique(np.concatenate([np.arange(20, 141, 5), [33, 35, 38, 112, 115, 118, 121]]))


def outside(boxes, outline, ground):
    """Points on the edges of `boxes` that lie off the real board, too near its edge or a board
    screw, or inside the ground."""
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
    return dict(ground=ground, edge=DISPLAY_Y, fine_x=CLEAR_X, arm=trace(points[1:], width, trim), blocks=mb.BLOCKS, j3="drawn",
                ground_leg=(left - 0.5, top, left + 0.5, DISPLAY_Y), feed_leg=(feed - 0.4, top, feed + 0.4, DISPLAY_Y))


def long(outline, trim=0.0, width=1.0):
    """The trace runs along the lower edge of the strip and steps up to pass the socket."""
    x0, y0, x1, y1 = BOARD
    sx0, sx1, s_top = SOCKET
    ground = [(x0, DISPLAY_Y, x1, y1), (x0, SLOT_Y, CLEAR_X, DISPLAY_Y), (sx0, y0, sx1, s_top),
              (x0, s_top, -12.5, SLOT_Y)]    # the last: the flex connector, moved up and out
    low, cross, leg, feed = -28.9, -23.8, -11.3, -8.3
    points = [(leg, low), (sx0 - 1.3, low), (sx0 - 1.3, cross), (sx1 + 1.3, cross), (sx1 + 1.3, low), (15.2, low), (15.2, low + 5.0)]
    return dict(ground=ground, edge=SLOT_Y, fine_x=x0, arm=trace(points, width, trim), j3="moved",
                blocks={ref: height for ref, height in mb.BLOCKS.items() if ref != "U1"},
                ground_leg=(leg - 0.5, low, leg + 0.5, SLOT_Y), feed_leg=(feed - 0.4, low, feed + 0.4, SLOT_Y))


LAYOUTS = {"corner": corner, "long": long}


def build(fine, eps_r, layout, active=0, copper_s_m=0.0, usb=False, port_ohm=common.Z0, port_farad=0.0, pcb=None, chosen=None):
    """Port 1 is the feed. `usb` adds the stand-in for the USB board, and port 2 between it and
    the main ground where the flex lands; `active` (0 or 1) is the driven port. `copper_s_m`
    gives the antenna trace the loss of copper of that conductivity; 0 leaves it without loss.
    `port_ohm` and `port_farad` are for a check run: a feed port of another resistance with a
    capacitor across it, which makes the antenna take power where it is far off tune. `chosen`
    puts the device around the real board `pcb`."""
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
        shapes = [shape for rect in layout["ground"] if (shape := clip(pcb.outline, rect))]
        _, hull = mb.bare_board(csx, pcb, 1.4e9, fr4=mb.laminate(chosen), plain=shapes, blocks=layout["blocks"])

    # The feed port fills one cell between the ground edge and the start of the feed leg. The
    # leg to ground reaches a cell into the ground, which keeps its end off the port's lines.
    fx0, fy0, fx1, fy1 = layout["feed_leg"]
    gx0, gy0, gx1, gy1 = layout["ground_leg"]
    metal = (csx.AddConductingSheet("antenna", conductivity=copper_s_m, thickness=COPPER_MM * 1e-3)
             if copper_s_m else csx.AddMetal("antenna"))
    for bx0, by0, bx1, by1 in [*layout["arm"], (gx0, gy0, gx1, edge + fine), (fx0, fy0, fx1, edge - 2 * fine / 3)]:
        metal.AddBox([bx0, by0, mb.FRONT], [bx1, by1, mb.FRONT], priority=10)
    middle = (fx0 + fx1) / 2 if port_farad else fx1
    ports = [fdtd.AddLumpedPort(1, port_ohm, [fx0, edge - fine, mb.FRONT], [middle, edge, mb.FRONT],
                                "y", float(active == 0), priority=5)]
    if port_farad:
        capacitor = csx.AddLumpedElement("capacitor", ny="y", caps=True, C=port_farad)
        capacitor.AddBox([middle, edge - fine, mb.FRONT], [fx1, edge, mb.FRONT], priority=5)

    x_lines, z_lines = [x0], [mb.BACK]
    if usb:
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
                fine_lines=([layout["fine_x"], x1] + [middle] * bool(port_farad), [y0, edge, DISPLAY_Y],
                            [mb.FRONT - 2 * fine, mb.FRONT - fine, mb.FRONT, mb.FRONT + fine, mb.FRONT + 2 * fine]),
                hull_lines=(x_lines, [y1], z_lines) if chosen is None else mb.with_device(csx, chosen, 1.4e9, hull, j3=layout["j3"]),
                mid=2.0)
    return fdtd, ports


def link_ohm(freqs, ohm, nh=np.inf, pf=0.0):
    """The impedance of a resistor with a coil and a capacitor across it; 0 ohm is plain metal."""
    if ohm == 0:
        return np.zeros(len(freqs), complex)
    w = 2 * np.pi * freqs
    y = 1 / ohm - 1j / (w * nh * 1e-9) + 1j * w * pf * 1e-12
    with np.errstate(divide="ignore", invalid="ignore"):
        return np.where(y == 0, np.inf, 1 / y)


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


def evaluate(result, link=None, port_farad=0.0):
    """Adds to a run: the share of the power the antenna takes that it radiates, and the
    efficiency without tuning parts, with the best parts that lose nothing and with the best
    real ones. `link` (ohm, nH, pF as for `link_ohm`) is the part in the link of a run with the
    USB board. `port_farad` is the capacitor of a check run, which is taken out again here."""
    freqs = result["freq_hz"]
    at = np.abs(freqs[:, None] - result["radiated_hz"]).argmin(axis=0)
    if link is None:
        s11, radiated = result["s"][:, 0, 0], np.real(result["radiated"][:, 0, 0])
    else:
        s11, radiated = with_link(result, link_ohm(freqs, *link))
    # The radiated share of what the antenna takes changes slowly with frequency.
    share = np.interp(freqs, result["radiated_hz"], radiated / (1 - np.abs(s11[at]) ** 2))
    z = 1 / ((1 - s11) / (1 + s11) / common.Z0 - 2j * np.pi * freqs * port_farad)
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
    args.add_argument("--trim", type=float, help="cut this many mm off the end of the trace")
    args.add_argument("--copper", type=float, default=0.0, help="conductivity of the antenna trace, S/m; 0: no loss")
    args.add_argument("--usb-link", type=float, nargs="+", metavar=("OHM", "NH"),
                      help="add the USB board, joined to the main ground by a resistor, with a coil and a capacitor (pF) "
                           "across it if given; 0: plain metal, inf: loose")
    args.add_argument("--device", type=device.options, help="put the device around the real board: none, all, name=value,...")
    args.add_argument("--port-ohm", type=float, default=common.Z0, help="check run: resistance of the port")
    args.add_argument("--port-pf", type=float, default=0.0, help="check run: capacitor across the port, pF")
    args.add_argument("--reuse", action="store_true", help="no field run: evaluate an earlier run's file again")
    args.add_argument("--out", default="gnss_copper")
    args = args.parse_args()

    if args.device and args.usb_link is not None:
        raise SystemExit("--device brings its own USB board; leave out --usb-link")
    pcb = Board(mb.BOARD_FILE)
    outline = pcb.outline
    layout = LAYOUTS[args.layout](outline, **({} if args.trim is None else {"trim": args.trim}))
    wrong = outside([*layout["arm"], layout["ground_leg"], layout["feed_leg"]], outline, layout["ground"])
    if wrong:
        raise SystemExit(f"antenna copper outside the free part of the real board at {wrong}")
    if args.reuse:
        result = common.load_json(args.out + ".json")
    else:
        usb = args.usb_link is not None
        result = common.run(lambda active: build(args.fine, args.eps, layout, active, args.copper, usb, args.port_ohm, args.port_pf * 1e-12,
                                                   pcb, args.device),
                            1 + usb, FREQS, radiated_hz=FREQS[RADIATED])
    evaluate(result, args.usb_link, args.port_pf * 1e-12)
    if args.device:
        result["device"] = args.device
    common.save_json(args.out + ".json", result)
    where = f"in the device: {device.describe(args.device)}" if args.device else "on a plain board of 42.2 x 67.2 mm"
    common.plot(args.out + ".png", f"Copper GNSS antenna ({args.layout}) {where}",
                {"without tuning parts": (FREQS, common.db(result["bare_s11"])),
                 "with the best real tuning parts": (FREQS, common.db(result["real_s11"]))},
                {}, marks=[(*band, name) for name, band in mb.GNSS_BANDS.items()])
    common.report(result)


if __name__ == "__main__":
    main()
