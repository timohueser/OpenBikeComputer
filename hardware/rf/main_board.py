"""The main board with one of its two antennas, bare or inside the device (`device.py`).

The board comes from its KiCad file (`hardware/projects/OBC_PCB`): the outline with its slots,
the ground copper, the antenna copper and the four large metal parts as blocks. The ground is
one block of metal, because vias join the layers: the pour of layer 2 from the back up to
layer 2, and on up to the front where the front layer is poured. A layer below layer 2 whose
pour differs from it is not in the model: copper that only layer 2 has stands through the
whole board.

Both printed antennas are fed from layer 2 to their feed pads. GNSS uses a copper sheet
and the four lumped matching parts at the feed. Its reference plane excludes the future
feed line, test pads and receiver. The display faces +z.

`--device` puts the device around the board: "none" is the bare board on the device's grid,
"all" the device with the middle of each range, and "name=value,..." changes one item of
`device.OPTIONS` at a time.

An efficiency here is the share of the power sent to an antenna that leaves the board as
radiation.
"""

import argparse
import hashlib
import os

import numpy as np

import common
import device
import ti_ifa
from board import Board, bounds, clipped

BOARD_FILE = os.path.join(os.path.dirname(__file__), "../projects/OBC_PCB/OBC_PCB.kicad_pcb")

# Millimetres, in the coordinates of the device export (hardware/enclosure): the faces of the
# laminate, and layer 2 from the board's layer stack.
FRONT, BACK = -3.850, -5.354
LAYER_2 = FRONT - 0.0994
Z_LINES = [LAYER_2 - 0.3, LAYER_2 - 0.1, LAYER_2, FRONT, FRONT + 0.1, FRONT + 0.3]
FR4_EPS, FR4_LOSS = 4.2, 0.02            # the layer stack gives 4.1 to 4.4 by layer
# Grounded envelopes measured from the laminate faces in KiCad's populated 3-D export.
BLOCKS = {"SH1": 2.235, "SH2": 2.235, "U1": 2.551, "J2": 2.015}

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
        if ref in ("SH1", "SH2"):
            # F.Fab is the frame. The lid overhangs it by 0.2 mm, towards AE2 on SH1.
            ground.AddBox([bx0 - 0.2, by0 - 0.2, z1 - 1.75], [bx1 + 0.2, by1 + 0.2, z1], priority=10)
            lines[0] += [bx0 - 0.2, bx1 + 0.2]
            lines[1] += [by0 - 0.2, by1 + 0.2]
            lines[2].append(z1 - 1.75)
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


def with_device(csx, chosen, f_ref, hull):
    """The grid lines of the board and, with `chosen` options, the device around it."""
    if chosen is None:
        return hull
    return [h + d for h, d in zip(hull, device.add(csx, chosen, f_ref, BACK, FRONT))]


def laminate(chosen):
    return device.FR4[chosen["fr4"]] if chosen else (FR4_EPS, FR4_LOSS)


def build_bluetooth(pcb, fine, no_ground=(), chosen=None):
    fdtd, csx = common.new_model(ti_ifa.F_LO, ti_ifa.F_HI)
    ground, hull = bare_board(csx, pcb, 2.45e9, no_ground, laminate(chosen))
    part = pcb.part("AE2")
    shape = outer(part["copper"][0])
    common.sheet(csx.AddMetal("antenna"), shape, FRONT)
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


# Candidate values from ANT1 towards U1. Q is an estimate near 1.4 GHz.
GNSS_TUNING = [("L across", 3.3e-9), ("C in line", 12e-12), ("C across", 10e-12), ("C in line", 22e-12)]
COIL_Q, CAP_Q = 60.0, 250.0
COPPER_MM, COPPER_S_M = 0.035, 5.8e7
F_LO, F_HI = 1.0e9, 1.8e9
FREQS = np.linspace(F_LO, F_HI, 161)
RADIATED = np.unique(np.concatenate([np.arange(20, 141, 5), [33, 35, 38, 112, 115, 118, 121]]))


def build_gnss(pcb, fine, no_ground=(), chosen=None):
    fdtd, csx = common.new_model(F_LO, F_HI)
    ground, hull = bare_board(csx, pcb, 1.4e9, no_ground, laminate(chosen))
    part = pcb.part("ANT1")
    arm, = part["copper"]
    feed, = part["pads"]["1"]
    metal = csx.AddConductingSheet("antenna", conductivity=COPPER_S_M, thickness=COPPER_MM * 1e-3)
    common.sheet(metal, arm, FRONT)
    common.sheet(metal, feed, FRONT)
    x0, y0, x1, y1 = bounds(part["pads"]["2"][0])
    ground.AddBox([x0, y0, LAYER_2], [x1, y1, FRONT], priority=10)
    # The pad straddles the ground edge. Only its inboard end is over In1.
    x0, _, x1, y1 = bounds(feed)
    edge = part["at"][1]
    port = fdtd.AddLumpedPort(1, common.Z0, [x0, edge, LAYER_2], [x1, y1, FRONT], "z", 1.0, priority=5)
    xs, ys = common.edge_lines(arm, fine)
    common.mesh(fdtd, csx, F_LO, F_HI, None, fine,
                fine_lines=([*xs, *hull[0][:2]], [*ys, hull[1][0], edge, y1, pcb.keepout("GNSS radiator")[3]], Z_LINES),
                hull_lines=with_device(csx, chosen, 1.4e9, hull))
    return fdtd, [port]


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


def sky_rhcp(far):
    """Fraction of total radiation in RHCP above a horizontal display, splitting the horizon bin."""
    theta, phi = far[:, 0], far[:, 1]
    weight = np.sin(np.radians(common.THETA))
    sky = np.clip((90 - common.THETA) / common.THETA[1] + 0.5, 0, 1)
    # openEMS nf2ff_results.E_cprh, omitting the phase factor of unit magnitude.
    right = np.abs(theta + 1j * phi) ** 2 / 2
    total = np.abs(theta) ** 2 + np.abs(phi) ** 2
    return (right.sum(axis=2) @ (sky * weight)) / (total.sum(axis=2) @ weight)


def gnss(pcb, args):
    if args.reuse:
        result = common.load_json(args.out + ".json")
        if result.get("layout") != "ANT1":
            raise SystemExit("--reuse requires a main board run with printed ANT1")
    else:
        result = common.run(lambda _: build_gnss(pcb, args.fine, args.no_ground, args.device),
                            1, FREQS, radiated_hz=FREQS[RADIATED])
        result["layout"] = "ANT1"
    freqs, sampled = result["freq_hz"], result["radiated_hz"]
    bare = result["s"][:, 0, 0]
    z = common.Z0 * (1 + bare) / (1 - bare)
    radiated = result["radiated"][:, 0, 0].real
    share = np.interp(freqs, sampled, radiated / np.interp(sampled, freqs, 1 - np.abs(bare) ** 2))
    s11, efficiency = with_tuning(freqs, z, share, GNSS_TUNING, COIL_Q, CAP_Q)
    best = best_tuning(freqs, z, share, COIL_Q, CAP_Q)
    best_s11, best_efficiency = with_tuning(freqs, z, share, best, COIL_Q, CAP_Q)
    sky = sky_rhcp(result["far"][0]) * np.interp(sampled, freqs, efficiency)
    result.update(s11=s11, efficiency=efficiency, radiated_share=share, tuning=GNSS_TUNING,
                  sky_rhcp_efficiency=sky, best_tuning=best, best_s11=best_s11, best_efficiency=best_efficiency)
    print("best tuning parts, from the antenna outwards:", ", ".join(f"{kind} {value:.2g}" for kind, value in best))
    for band, (lo, hi) in GNSS_BANDS.items():
        pick = (freqs >= lo) & (freqs <= hi)
        above = sky[(sampled >= lo) & (sampled <= hi)]
        print(f"{band}: fixed match {100 * efficiency[pick].mean():.1f} % total, "
              f"{100 * above.mean():.1f} % sky RHCP, worst S11 {common.db(s11[pick]).max():.1f} dB, "
              f"retuned {100 * best_efficiency[pick].mean():.1f} % total")
    common.plot(args.out + ".png", f"GNSS antenna on the main board, {args.where}",
                {"fixed match": (freqs, common.db(s11)), "retuned": (freqs, common.db(best_s11))}, {},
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
    args.add_argument("--antenna", choices=["gnss", "bluetooth"], required=True)
    args.add_argument("--fine", type=float, help="largest cell across the antenna, mm (default 0.2)")
    args.add_argument("--device", metavar="none|all|NAME=VALUE,...",
                      help="put the device around the board: " + "; ".join(
                          f"{name}: {'|'.join(values)}" for name, (_, values) in device.OPTIONS.items()))
    args.add_argument("--board", default=BOARD_FILE, help="KiCad board file")
    args.add_argument("--no-ground", action="append", default=[], metavar="X0,Y0,X1,Y1",
                      type=lambda text: tuple(float(v) for v in text.split(",")),
                      help="try a layout change: no ground pour in this rectangle, on any layer")
    args.add_argument("--reuse", action="store_true", help="gnss: no field run, the board comes from an earlier run's file")
    args.add_argument("--out")
    args = args.parse_args()
    if args.reuse and (args.antenna == "bluetooth" or args.fine or args.no_ground or args.device):
        raise SystemExit("--reuse reads the gnss board of an earlier run: it takes no --fine, --no-ground or --device")
    if args.device:
        args.device = device.options(args.device)
        if args.device["patch"] != "off":
            raise SystemExit("The ground comes from KiCad. Use gnss_copper.py to vary the patch.")
    if args.device and args.device["link"] == "port":
        raise SystemExit("link=port is a port of gnss_copper.py; here the link is coils, metal or loose")
    args.fine = args.fine or 0.2
    args.out = args.out or f"main_board_{args.antenna}"
    if args.reuse:
        args.device = common.load_json(args.out + ".json").get("device")
    args.where = "bare" if args.device is None else "in the device: " + device.describe(args.device)
    print(args.where)
    if not args.reuse:
        inputs = {"board": args.board}
        if args.device:
            inputs["manifest"] = os.path.join(device.EXPORT, "manifest.json")
        hashes = {}
        for name, path in inputs.items():
            with open(path, "rb") as f:
                hashes[name] = hashlib.file_digest(f, "sha256").hexdigest()
    result = (bluetooth if args.antenna == "bluetooth" else gnss)(Board(args.board), args)
    if not args.reuse:
        result.update(sha256=hashes, fine_mm=args.fine, no_ground=args.no_ground)
    if args.device is not None:
        result["device"] = args.device
    common.save_json(args.out + ".json", result)
    common.report(result)


if __name__ == "__main__":
    main()
