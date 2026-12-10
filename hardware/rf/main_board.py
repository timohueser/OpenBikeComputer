"""The main board with one of its two antennas, bare or inside the device (`device.py`).

The board comes from its KiCad file (`hardware/projects/OBC_PCB`): the outline with its slots,
the ground copper, the antenna copper and the four large metal parts as blocks. The ground is
one block of metal, because vias join the layers: the pour of layer 2 from the back up to
layer 2, and on up to the front where the front layer is poured. A layer below layer 2 whose
pour differs from it is not in the model: copper that only layer 2 has stands through the
whole board.

Each antenna is built like its reference case, so that the two can be compared:

- `--antenna bluetooth`: the printed 2.4 GHz antenna (AE2), fed like `ti_ifa.py` through a
  port from layer 2 up to its feed leg.
- `--antenna gnss`: the Taoglas GGBLA.125.A (ANT1), built like `taoglas_ggbla125.py`: a port
  at the feed and one across the gap from the feed pad to each end pad; the part and the
  tuning parts are added by calculation. The board's tuning parts have the values of the data
  sheet's corner layout. The copper next to the part is not laid out as on any board the
  part was fitted to, so the GNSS numbers of this model are no forecast. Each is printed with
  how far the solver's balance of power may put it off, and with the figure by the ports.
- `--antenna gnss-test`: the same part in the data sheet's corner layout, which its stand-in
  holds for, in the lower right corner along the long edge: a test antenna for the device.

`--device` puts the device around the board: "none" is the bare board on the device's grid,
"all" the device with the middle of each range, and "name=value,..." changes one item of
`device.OPTIONS` at a time.

An efficiency here is the share of the power sent to an antenna that leaves the board as
radiation.
"""

import argparse
import itertools
import os

import numpy as np

import common
import device
import taoglas_ggbla125 as taoglas
import ti_ifa
from board import Board, bounds, clipped

BOARD_FILE = os.path.join(os.path.dirname(__file__), "../projects/OBC_PCB/OBC_PCB.kicad_pcb")

# Millimetres, in the coordinates of the device export (hardware/enclosure): the faces of the
# laminate, and layer 2 from the board's layer stack.
FRONT, BACK = -3.850, -5.354
LAYER_2 = FRONT - 0.0994
Z_LINES = [LAYER_2 - 0.3, LAYER_2 - 0.1, LAYER_2, FRONT, FRONT + 0.1, FRONT + 0.3]
FR4_EPS, FR4_LOSS = 4.2, 0.02            # the layer stack gives 4.1 to 4.4 by layer
# Metal parts as blocks, with their height over the board: the two shield cans, the GNSS
# module and the SD card socket.
BLOCKS = {"SH1": 2.15, "SH2": 2.15, "U1": 2.5, "J2": 1.9}

GNSS_BANDS = {"L5": (1.164e9, 1.189e9), "L1": (1.559e9, 1.606e9)}
# Values a tuning part can have: capacitors in farad, coils in henry (E12 steps).
E12 = np.array([1.0, 1.2, 1.5, 1.8, 2.2, 2.7, 3.3, 3.9, 4.7, 5.6, 6.8, 8.2])
CAPACITORS = np.concatenate([[0.5e-12, 0.7e-12], E12 * 1e-12, E12 * 1e-11])
COILS = np.concatenate([E12 * 1e-9, E12[:7] * 1e-8])


def bare_board(csx, pcb, f_ref, no_ground=(), fr4=(FR4_EPS, FR4_LOSS), plain=None, blocks=BLOCKS):
    """The board without antenna copper. Returns the ground metal and grid lines at its parts.
    `no_ground` lists rectangles (x0, y0, x1, y1) that lose their ground pour on all layers: a
    layout change to try before it is drawn. With `plain`, a list of shapes, the ground fills
    them on all layers in place of the drawn pours; a shape past the outline widens the board."""
    fr4 = common.lossy(csx, "fr4", *fr4, f_ref)
    for shape in [pcb.outline, *(plain or ())]:
        common.slab(fr4, shape, BACK, FRONT, priority=1)
    # The pours lie under the laminate that `no_ground` puts in their place. That lies under
    # the openings of the board, and those under all other metal.
    ground = csx.AddMetal("ground")
    for shape in plain or ():
        common.slab(ground, shape, BACK, FRONT, priority=3)
    for shape in pcb.fills("In1.Cu") if plain is None else ():
        common.slab(ground, shape, BACK, LAYER_2, priority=3)
    # A front pour that only lay over layer 2 would be a resonator of its own.
    for shape in pcb.fills("F.Cu") if plain is None else ():
        common.slab(ground, shape, LAYER_2, FRONT, priority=3)
    for rectangle in no_ground:
        bare = clipped(pcb.outline, *rectangle)
        if bare:
            common.slab(fr4, bare, BACK, FRONT, priority=4)
    opening = csx.AddMaterial("opening")
    for shape in pcb.openings:
        common.slab(opening, shape, BACK, FRONT, priority=5)
    x0, y0, x1, y1 = bounds(pcb.outline)
    lines = [[x0, x1], [y0, y1], [BACK]]
    for ref, height in blocks.items():
        part = pcb.part(ref)
        bx0, by0, bx1, by1 = part["body"]
        z0, z1 = (LAYER_2, FRONT + height) if part["front"] else (BACK - height, BACK)
        ground.AddBox([bx0, by0, z0], [bx1, by1, z1], priority=10)
        lines[0] += [bx0, bx1]
        lines[1] += [by0, by1]
        lines[2] += [z0, z1]
    for shape in pcb.openings:
        ox0, oy0, ox1, oy1 = bounds(shape)
        lines[0] += [ox0, ox1]
        lines[1] += [oy0, oy1]
    return ground, lines


def outer(shape):
    """A copper shape without its holes: KiCad draws a hole as a loop off the outline."""
    out = []
    for point in shape:
        if point in out[1:]:
            del out[out.index(point) + 1:]
        elif point not in out:      # a shape may end on its first point
            out.append(point)
    return out


def rectangle(x0, y0, x1, y1):
    return [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]


def with_device(csx, chosen, f_ref, hull, clear=None):
    """The grid lines of the board and, with `chosen` options, the device around it."""
    if chosen is None:
        return hull
    return [h + d for h, d in zip(hull, device.add(csx, chosen, f_ref, BACK, FRONT, clear))]


def laminate(chosen):
    return device.FR4[chosen["fr4"]] if chosen else (FR4_EPS, FR4_LOSS)


def build_bluetooth(pcb, fine, no_ground=(), chosen=None):
    fdtd, csx = common.new_model(ti_ifa.F_LO, ti_ifa.F_HI)
    ground, hull = bare_board(csx, pcb, 2.45e9, no_ground, laminate(chosen))
    part = pcb.part("AE2")
    shape = outer(part["copper"][0])
    if chosen and chosen["copper"] == "real":
        conductivity, thickness = device.COPPER
        copper = csx.AddConductingSheet("antenna", conductivity=conductivity, thickness=thickness)
    else:
        copper = csx.AddMetal("antenna")
    common.sheet(copper, shape, FRONT)
    x0, y0, x1, y1 = bounds(part["pads"]["2"][0])       # the via of the leg to ground
    ground.AddBox([x0, y0, LAYER_2], [x1, y1, FRONT], priority=10)
    x0, y0, x1, y1 = bounds(part["pads"]["1"][0])       # the end of the feed leg
    port = fdtd.AddLumpedPort(1, common.Z0, [x0, y0, LAYER_2], [x1, y1, FRONT], "z", 1.0, priority=5)

    xs, ys = common.edge_lines(shape, fine)
    ax0, ay0, ax1, ay1 = bounds(shape)
    clear = pcb.keepout("2G4 radiator")
    # As in the reference model: the fine area spans the cleared area, and the ground edge gets
    # one line a third of a cell inside it; the line outside comes from the antenna.
    common.mesh(fdtd, csx, ti_ifa.F_LO, ti_ifa.F_HI, None, fine,
                fine_lines=([clear[0], clear[2], *xs], [ay0 - 1, clear[1] - fine / 3, hull[1][1], *ys], Z_LINES),
                hull_lines=with_device(csx, chosen, 2.45e9, hull), mid=1.5)
    return fdtd, [port]


def build_gnss(pcb, fine, active, no_ground=(), chosen=None):
    """Port 1 is the feed, port 2 the gap from the feed pad to the end pad of pin 3, port 3 the
    gap to the end pad of pin 2: the order of `taoglas_ggbla125.py`, whose right end pad is
    pin 3. `active` (0 to 2) is the driven port."""
    fdtd, csx = common.new_model(taoglas.F_LO, taoglas.F_HI)
    ground, hull = bare_board(csx, pcb, 1.4e9, no_ground, laminate(chosen))
    part = pcb.part("ANT1")
    clear = pcb.keepout("GNSS RF reservation")
    feed_pad, stem = sorted((bounds(s) for s in part["pads"]["1"]), key=lambda b: b[0] - b[2])
    # The feed trace ends at the edge of the cleared area, where the ground begins. As in the
    # reference model, the feed port fills one cell between that edge and the trace.
    edge = stem[3]
    assert abs(edge - clear[3]) < 0.01, "the feed trace does not end at the edge of the cleared area"
    pads = csx.AddMetal("pads")
    shapes = [[(stem[0], stem[1]), (stem[2], stem[1]), (stem[2], edge - 2 * fine / 3), (stem[0], edge - 2 * fine / 3)]]
    shapes += [s for s in part["pads"]["1"] if bounds(s) != stem]
    shapes += [outer(s) for pin in "23" for s in part["pads"][pin]]
    for shape in shapes:
        common.sheet(pads, shape, FRONT)
    ground.AddBox([stem[0], edge, LAYER_2], [stem[2], edge + fine, FRONT], priority=10)
    ports = [fdtd.AddLumpedPort(1, common.Z0, [stem[0], edge, FRONT], [stem[2], edge - fine, FRONT],
                                "y", float(active == 0), priority=5)]
    middle = (feed_pad[1] + feed_pad[3]) / 2
    for number, pin in ((2, "3"), (3, "2")):
        end_pad = min((bounds(s) for s in part["pads"][pin]), key=lambda b: abs((b[0] + b[2]) / 2 - part["at"][0]))
        side = np.sign(end_pad[0] - feed_pad[0])
        # From the grid line inside the end pad to the one inside the feed pad.
        start = (end_pad[0] if side > 0 else end_pad[2]) + side * fine / 3
        stop = (feed_pad[2] if side > 0 else feed_pad[0]) - side * fine / 3
        ports.append(fdtd.AddLumpedPort(number, common.Z0, [start, middle - 0.5, FRONT], [stop, middle + 0.5, FRONT],
                                        "x", float(active == number - 1), priority=5))
    # The 0 ohm links from the end pins to ground. No track joins them to the antenna copper
    # yet, so each gets a straight piece of copper to it.
    for ref, pin in (("R26", "2"), ("R27", "3")):
        link = pcb.part(ref)
        signal, = [n for n, net in link["nets"].items() if net != "GND"]
        both = bounds([p for shape in link["pads"].values() for s in shape for p in s])
        pads.AddBox([both[0], both[1], FRONT], [both[2], both[3], FRONT], priority=10)
        gx0, gy0, gx1, gy1 = bounds(link["pads"]["2" if signal == "1" else "1"][0])
        ground.AddBox([gx0, gy0, LAYER_2], [gx1, gy1, FRONT], priority=10)
        sx0, sy0, sx1, sy1 = bounds(link["pads"][signal][0])
        centre = (sx0 + sx1) / 2
        near = min((p for s in part["pads"][pin] for p in s), key=lambda p: abs(p[0] - centre) + abs(p[1] - (sy0 + sy1) / 2))
        reach = near[0] - 0.2 * np.sign(centre - near[0])
        pads.AddBox([min(reach, centre), sy0, FRONT], [max(reach, centre), sy1, FRONT], priority=10)

    xs, ys = map(list, zip(*(common.edge_lines(s, fine) for s in shapes)))
    common.mesh(fdtd, csx, taoglas.F_LO, taoglas.F_HI, None, fine,
                fine_lines=([clear[0], hull[0][1], *itertools.chain(*xs)],
                            [clear[1], clear[3], middle - 0.5, middle + 0.5, *itertools.chain(*ys)], Z_LINES),
                hull_lines=with_device(csx, chosen, 1.4e9, hull), mid=1.5)
    return fdtd, ports


def build_gnss_test(pcb, fine, active, chosen=None):
    """The part in the data sheet's corner layout (`taoglas.CORNER`), in the lower right corner
    along the long edge. No place on our outline holds that layout unchanged, so the board is
    ours with its ground poured everywhere, widened in that corner to the data sheet's straight
    edges, 2 mm past the cleared area. Two housing screws would sit on that corner; the device
    leaves them out. The ports are those of `taoglas.build`, turned; the copper and the ports
    rank above the cut that clears the area, in the order of `taoglas.build`."""
    layout = taoglas.CORNER
    _, edge_y, edge_x, _ = bounds(pcb.outline)

    def at(x, y):
        # The data sheet's x runs along the edge towards the corner (here -y), its y out of the
        # board (here +x).
        return edge_x + y, edge_y + taoglas.CORNER_EDGE - x

    def box(x0, y0, x1, y1):
        (ax, ay), (bx, by) = at(x0, y0), at(x1, y1)
        return min(ax, bx), min(ay, by), max(ax, bx), max(ay, by)

    clear_left, clear_right, clear_y = layout["clear"]
    fdtd, csx = common.new_model(taoglas.F_LO, taoglas.F_HI)
    corner = box(clear_left - 2, clear_y - 2, taoglas.CORNER_EDGE, 0)
    ground, hull = bare_board(csx, pcb, 1.4e9, [box(clear_left, clear_y, taoglas.CORNER_EDGE, 0)], laminate(chosen),
                             plain=[pcb.outline, rectangle(*corner)])
    feed, end = taoglas.FEED_PAD, taoglas.END_PAD
    stem_left, stem_right = layout["stem"]
    pads = csx.AddMetal("pads")
    for shape in [feed, (stem_left, clear_y + 2 * fine / 3, stem_right, taoglas.PAD_BOTTOM), end,
                  (-end[2], end[1], -end[0], end[3]), *layout["copper"]]:
        x0, y0, x1, y1 = box(*shape)
        pads.AddBox([x0, y0, FRONT], [x1, y1, FRONT], priority=30)
    x, y, inner, outer_radius = layout["bend"]
    arc = np.linspace(0, np.pi / 2, 13)
    common.sheet(pads, [at(x + r * np.sin(a), y + r * np.cos(a)) for r, turn in ((outer_radius, arc), (inner, arc[::-1])) for a in turn], FRONT, 30)
    links = csx.AddMetal("links")
    for shape in layout["links"]:
        x0, y0, x1, y1 = box(*shape)
        links.AddBox([x0, y0, FRONT], [x1, y1, FRONT], priority=30)
    ports = [fdtd.AddLumpedPort(1, common.Z0, [*at(stem_left, clear_y), FRONT], [*at(stem_right, clear_y + fine), FRONT],
                                "x", float(active == 0), priority=25)]
    for number, side in ((2, 1), (3, -1)):
        ports.append(fdtd.AddLumpedPort(
            number, common.Z0, [*at(side * (end[0] + fine / 3), taoglas.GAP_Y[0]), FRONT],
            [*at(side * (feed[2] - fine / 3), taoglas.GAP_Y[1]), FRONT], "y", float(active == number - 1), priority=25))
    common.mesh(fdtd, csx, taoglas.F_LO, taoglas.F_HI, pads, fine,
                fine_lines=([edge_x + v for v in (clear_y, *taoglas.GAP_Y, 0.0)],
                            [edge_y + taoglas.CORNER_EDGE - v for v in (clear_left, clear_right)], Z_LINES),
                hull_lines=with_device(csx, chosen, 1.4e9, hull, corner), mid=1.5)
    return fdtd, ports


def part_impedance(kind, value, w, coil_q, cap_q):
    """A coil ("L") or capacitor ("C") with a loss resistance of its reactance over its quality."""
    reactance = w * value if kind == "L" else -1 / (w * value)
    return abs(reactance) / (coil_q if kind == "L" else cap_q) + 1j * reactance


def with_tuning(freqs, z_antenna, share, tuning, coil_q=np.inf, cap_q=np.inf):
    """The reflection at the feed and the efficiency with the parts of `tuning`, listed from
    the antenna outwards as ("C across", farad) or ("L in line", henry). Each part passes on
    the share of its power that its own loss leaves."""
    w = 2 * np.pi * freqs
    z, passed = z_antenna, share
    for kind, value in tuning:
        own = part_impedance(kind[0], value, w, coil_q, cap_q)
        if kind.endswith("across"):
            after = 1 / (1 / z + 1 / own)
            passed = passed * np.real(1 / z) / np.real(1 / after)
        else:
            after = z + own
            passed = passed * np.real(z) / np.real(after)
        z = after
    s11 = (z - common.Z0) / (z + common.Z0)
    return s11, (1 - np.abs(s11) ** 2) * passed


def best_tuning(freqs, z_antenna, share, coil_q=np.inf, cap_q=np.inf):
    """The parts for the board's four tuning places (from the antenna outwards: across the
    feed, in the feed, across, in the feed) that give the highest product of the efficiencies
    in the two GNSS bands. `share` is what the antenna radiates of the power that reaches it.
    Without `coil_q` and `cap_q` the parts lose nothing."""
    in_bands = [(freqs >= lo) & (freqs <= hi) for lo, hi in GNSS_BANDS.values()]
    pick = np.any(in_bands, axis=0)
    w, z0 = 2 * np.pi * freqs[pick], z_antenna[pick]
    kinds = [None] + [("C", c) for c in CAPACITORS] + [("L", coil) for coil in COILS]
    parts = np.array([part_impedance(k, v, w, coil_q, cap_q) for k, v in kinds[1:]])
    across = np.concatenate([[0 * w], 1 / parts])       # admittances; none first
    in_line = np.concatenate([[0 * w], parts])          # impedances
    best = (-1.0, ())
    for first, y1 in enumerate(1 / z0 + across):
        passed = np.real(1 / z0) / np.real(y1)
        z2 = 1 / y1 + in_line[:, None, None, :]
        passed = passed * np.real(1 / y1) / np.real(z2)
        y3 = 1 / z2 + across[None, :, None, :]
        passed = passed * np.real(1 / z2) / np.real(y3)
        z4 = 1 / y3 + in_line[None, None, :, :]
        passed = passed * np.real(1 / y3) / np.real(z4)
        efficiency = (1 - np.abs((z4 - common.Z0) / (z4 + common.Z0)) ** 2) * passed * share[pick]
        both = np.prod([efficiency[..., band[pick]].mean(axis=-1) for band in in_bands], axis=0)
        if both.max() > best[0]:
            best = (both.max(), (first, *np.unravel_index(np.argmax(both), both.shape)))
    places = ("across", "in line", "across", "in line")
    return [(f"{kinds[i][0]} {place}", kinds[i][1]) for i, place in zip(best[1], places) if i]


def gnss(pcb, args):
    freqs = np.linspace(taoglas.F_LO, taoglas.F_HI, 161)
    if args.reuse:
        result = common.load_json(args.out + ".json")
    elif args.antenna == "gnss-test":
        result = common.run(lambda active: build_gnss_test(pcb, args.fine, active, args.device), 3, freqs, radiated_hz=freqs[20:141:5])
    else:
        result = common.run(lambda active: build_gnss(pcb, args.fine, active, args.no_ground, args.device), 3, freqs,
                            radiated_hz=freqs[20:141:5])
    s11, efficiency = taoglas.with_part(result, tuning=taoglas.CORNER["tuning"])
    z_antenna, share = taoglas.antenna(result)
    best = best_tuning(freqs, z_antenna, share)
    best_s11, best_efficiency = taoglas.with_part(result, tuning=best)
    result.update(s11=s11, efficiency=efficiency, radiated_share=share, best_tuning=best,
                  best_s11=best_s11, best_efficiency=best_efficiency)
    print("best tuning parts, from the antenna outwards:", ", ".join(f"{kind} {value:.2g}" for kind, value in best))
    for band, (lo, hi) in GNSS_BANDS.items():
        pick = (freqs >= lo) & (freqs <= hi)
        print(f"{band}: {common.db(s11)[pick].mean():.1f} dB reflected. With the board's tuning parts "
              f"{taoglas.figures(result, pick, taoglas.CORNER['tuning'])}; with the best ones "
              f"{taoglas.figures(result, pick, best)}; if nothing came back {taoglas.figures(result, pick)}")
    common.plot(args.out + ".png", f"GNSS antenna on the main board, {args.where}",
                {"the board's tuning parts": (freqs, common.db(s11)), "best tuning parts": (freqs, common.db(best_s11))}, {},
                marks=[(*band, name) for name, band in GNSS_BANDS.items()])
    return result


def bluetooth(pcb, args):
    result, curve = ti_ifa.measure(lambda: build_bluetooth(pcb, args.fine, args.no_ground, args.device),
                                   np.union1d(ti_ifa.FREQS[::5], ti_ifa.BLUETOOTH))
    common.plot(args.out + ".png", f"Bluetooth antenna on the main board, {args.where}", {"our board": (ti_ifa.FREQS, curve)},
                {k: (np.array(v)[:, 0] * 1e9, np.array(v)[:, 1]) for k, v in list(ti_ifa.PUBLISHED.items())[:1]},
                marks=[(2.40e9, 2.48e9, "Bluetooth")])
    return result


def main():
    args = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    args.add_argument("--antenna", choices=["gnss", "gnss-test", "bluetooth"], required=True)
    args.add_argument("--fine", type=float, help="largest cell across the antenna, mm (gnss 0.3, bluetooth 0.2)")
    args.add_argument("--device", type=device.options, metavar="none|all|NAME=VALUE,...",
                      help="put the device around the board: " + "; ".join(
                          f"{name}: {'|'.join(values)} ({default})" for name, (default, values) in device.OPTIONS.items()))
    args.add_argument("--board", default=BOARD_FILE, help="KiCad board file")
    args.add_argument("--no-ground", action="append", default=[], metavar="X0,Y0,X1,Y1",
                      type=lambda text: tuple(float(v) for v in text.split(",")),
                      help="try a layout change: no ground pour in this rectangle, on any layer")
    args.add_argument("--reuse", action="store_true", help="gnss: no field run, the board comes from an earlier run's file")
    args.add_argument("--out")
    args = args.parse_args()
    if args.reuse and (args.antenna == "bluetooth" or args.fine or args.no_ground):
        raise SystemExit("--reuse reads the gnss board of an earlier run: it takes no --fine and no --no-ground")
    if args.device and args.device["link"] == "port":
        raise SystemExit("link=port is a port of gnss_copper.py; here the link is coils, metal or loose")
    args.fine = args.fine or (0.2 if args.antenna == "bluetooth" else 0.3)
    args.out = args.out or f"main_board_{args.antenna}"
    args.where = "bare" if args.device is None else "in the device: " + device.describe(args.device)
    print(args.where)
    result = (bluetooth if args.antenna == "bluetooth" else gnss)(Board(args.board), args)
    if args.device is not None:
        result["device"] = args.device
    common.save_json(args.out + ".json", result)
    common.report(result)


if __name__ == "__main__":
    main()
