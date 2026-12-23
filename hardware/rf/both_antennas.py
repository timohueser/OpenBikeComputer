"""How much of the Bluetooth transmitter's power reaches the GNSS feed: both printed antennas of the
main board in one model.

Bluetooth is driven. The GNSS feed listens at 50 ohm ahead of its tuning parts, which take off
more. The grid is coarser than that of `main_board.py`, because both antennas need fine cells.
"""

import argparse

import numpy as np

import common
import device
import main_board as mb
from board import Board, bounds

F_LO, F_HI = 1.1e9, 2.6e9
FREQS = np.linspace(F_LO, F_HI, 151)
F_REF = 2.0e9


def build(pcb, fine, chosen):
    fdtd, csx = common.new_model(F_LO, F_HI)
    ground, hull = mb.bare_board(csx, pcb, F_REF, (), mb.laminate(chosen))
    xs, ys, ports = [], [], []
    for number, (ref, drive) in enumerate((("AE2", 1.0), ("ANT1", 0.0)), 1):
        part = pcb.part(ref)
        shape = mb.outer(part["copper"][0])
        copper = csx.AddMetal(f"antenna {ref}")
        common.sheet(copper, shape, mb.FRONT)
        x0, y0, x1, y1 = bounds(part["pads"]["2"][0])
        ground.AddBox([x0, y0, mb.LAYER_2], [x1, y1, mb.FRONT], priority=10)
        feed = part["pads"]["1"][0]
        x0, y0, x1, y1 = bounds(feed)
        if ref == "ANT1":
            # The pad straddles the ground edge. Only its inboard end is over In1.
            common.sheet(copper, feed, mb.FRONT)
            y0 = part["at"][1]
            ys += [y0, y1, pcb.keepout("GNSS radiator")[3]]
        else:
            ys += [bounds(shape)[1] - 1, pcb.keepout("2G4 radiator")[1] - fine / 3]
        ports.append(fdtd.AddLumpedPort(number, common.Z0, [x0, y0, mb.LAYER_2], [x1, y1, mb.FRONT],
                                        "z", drive, priority=5))
        edges = common.edge_lines(shape, fine)
        xs += edges[0]
        ys += edges[1]
    common.mesh(fdtd, csx, F_LO, F_HI, None, fine,
                fine_lines=([*xs, *hull[0][:2]], [*ys, *hull[1][:2]], mb.Z_LINES),
                hull_lines=mb.with_device(csx, chosen, F_REF, hull), mid=1.5)
    return fdtd, ports


def main():
    args = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    args.add_argument("--device", type=device.options, help="as for main_board.py")
    args.add_argument("--fine", type=float, default=0.3, help="largest cell across the antennas, mm")
    args.add_argument("--out", default="both_antennas")
    args = args.parse_args()
    pcb = Board(mb.BOARD_FILE)
    result = common.run(lambda _: build(pcb, args.fine, args.device), 2, FREQS, driven=1)
    common.save_json(args.out + ".json", result)
    for f in (2.402e9, 2.44e9, 2.48e9):
        s = result["s"][np.abs(FREQS - f).argmin(), :, 0]
        print(f"{f / 1e6:.0f} MHz: {common.db(s[0]):.1f} dB reflected, {common.db(s[1]):.1f} dB into the GNSS feed")
    common.report(result)


if __name__ == "__main__":
    main()
