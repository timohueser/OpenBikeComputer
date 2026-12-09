"""Reference case 2: the Taoglas GGBLA.125.A on the 80 x 40 mm test board of its data sheet.

The board copper, the cleared area and the three tuning parts come from the data sheet
(SPE-19-8-045-N, sections 6 and 7). The inside of the ceramic part is not public, so the model
replaces the part by a stand-in: a capacitance from the feed pad to each of the two end pads.
The two sides differ, which makes the current circle the cleared area, and that loop drives the
ground plane. The stand-in has one resonance; the real part has two (section 3.1). So there is
one pair of capacitances per GNSS band, each chosen so that its dip sits where the published
one does. Depth and width of the dip, the efficiency and the change with the board length
(section 10) are not fitted: they test the stand-in.

Assumed, because the data sheet does not say: the board is 1.6 mm FR4.
"""

import argparse

import numpy as np

import common

# Millimetres. x runs along the long board edge from the middle of the antenna, y from that
# edge into the board (negative), z from the bottom of the board upwards.
BOARD_Y, BOARD_T = -40.0, 1.6
CLEAR_X, CLEAR_Y = 7.5, -10.15                 # cleared area: |x| < 7.5, y > -10.15
PAD_TOP, PAD_BOTTOM = -0.35, -3.25
FEED_PAD = (-3.05, PAD_BOTTOM, 3.05, PAD_TOP)
FEED_TRACE_HALF = 0.65
SIDE_PAD = [(3.95, -1.35, 7.00, PAD_TOP), (3.95, PAD_BOTTOM, 5.30, PAD_TOP)]   # right; left mirrors
LINK = (6.80, -1.10, 7.70, -0.60)              # the 0 ohm part from a side pad to ground
COUPLING_Y = (-2.30, -1.30)                    # where the stand-in capacitances sit
FR4_EPS, FR4_LOSS = 4.4, 0.02

# Tuning parts of the data sheet: C1 across the feed where it leaves the cleared area, then
# LINE_MM of 50 ohm line, then C2 in line.
C1, C2, LINE_MM, LINE_EPS = 1.2e-12, 3.9e-12, 3.0, 2.9

F_LO, F_HI = 1.0e9, 1.8e9
BANDS = {"L5": 1.17645e9, "L1": 1.57542e9}
STAND_IN_PF = {"L5": (1.95, 1.07), "L1": (1.15, 0.63)}   # per band: the two capacitances

# Read off the charts of sections 3.1 and 3.3: MHz, dB and MHz, %.
PUBLISHED = [
    (1020, -0.5), (1060, -0.7), (1100, -1.3), (1120, -2.0), (1140, -3.3), (1160, -5.5),
    (1180, -9.7), (1200, -14.6), (1220, -14.8), (1240, -11.4), (1260, -9.0), (1280, -7.5),
    (1300, -6.5), (1340, -6.1), (1380, -6.2), (1420, -6.3), (1460, -6.9), (1500, -8.2),
    (1540, -9.3), (1560, -10.3), (1580, -11.3), (1600, -12.9), (1620, -14.0), (1640, -15.1),
    (1660, -14.8), (1680, -13.4), (1700, -11.3), (1720, -9.4), (1740, -7.7), (1760, -6.2),
    (1780, -5.1), (1800, -4.4),
]
PUBLISHED_EFFICIENCY = [
    (1100, 15), (1150, 54), (1175, 74), (1200, 87), (1225, 88), (1250, 85), (1300, 76),
    (1350, 70), (1400, 67), (1450, 71), (1500, 77), (1550, 84), (1575, 87), (1600, 91),
    (1650, 90), (1700, 80), (1750, 65), (1800, 49),
]


def build(c_low, c_high, board_length, fine):
    board_x = board_length / 2
    fdtd, csx = common.new_model(F_LO, F_HI)
    top = BOARD_T

    fr4 = common.lossy(csx, "fr4", FR4_EPS, FR4_LOSS, 1.4e9)
    fr4.AddBox([-board_x, BOARD_Y, 0], [board_x, 0, top], priority=1)

    # Top and bottom copper are joined by vias all around: one block of metal.
    ground = csx.AddMetal("ground")
    ground.AddBox([-board_x, BOARD_Y, 0], [-CLEAR_X, 0, top], priority=10)
    ground.AddBox([CLEAR_X, BOARD_Y, 0], [board_x, 0, top], priority=10)
    ground.AddBox([-CLEAR_X, BOARD_Y, 0], [CLEAR_X, CLEAR_Y, top], priority=10)

    # The port fills one cell between the ground edge and the start of the feed trace.
    trace_start = CLEAR_Y + 2 * fine / 3
    pads = csx.AddMetal("pads")
    pads.AddBox([FEED_PAD[0], FEED_PAD[1], top], [FEED_PAD[2], FEED_PAD[3], top], priority=10)
    pads.AddBox([-FEED_TRACE_HALF, trace_start, top], [FEED_TRACE_HALF, PAD_BOTTOM, top], priority=10)
    links = csx.AddMetal("links")
    for side, farad in ((1, c_high), (-1, c_low)):
        for x0, y0, x1, y1 in SIDE_PAD:
            pads.AddBox([side * x0, y0, top], [side * x1, y1, top], priority=10)
        links.AddBox([side * LINK[0], LINK[1], top], [side * LINK[2], LINK[3], top], priority=10)
        # From the grid line inside the feed pad to the one inside the end pad.
        coupling = csx.AddLumpedElement(f"coupling{side}", ny="x", caps=True, C=farad)
        coupling.AddBox([side * (FEED_PAD[2] - fine / 3), COUPLING_Y[0], top],
                        [side * (SIDE_PAD[0][0] + fine / 3), COUPLING_Y[1], top], priority=5)

    port = fdtd.AddLumpedPort(1, common.Z0, [-FEED_TRACE_HALF, CLEAR_Y, top],
                              [FEED_TRACE_HALF, CLEAR_Y + fine, top], "y", 1.0, priority=5)

    common.mesh(
        fdtd, csx, F_LO, F_HI, pads, fine,
        fine_lines=([-CLEAR_X, CLEAR_X], [CLEAR_Y, *COUPLING_Y, 0.0], [top, top + fine]),
        hull_lines=([-board_x, board_x], [BOARD_Y], np.linspace(0, top, 5)), mid=4.0,
    )
    return fdtd, port


def through_tuning_parts(freqs, z_antenna):
    """The reflection a test cable sees: the antenna behind C1, the line and C2."""
    w = 2 * np.pi * freqs
    z = 1 / (1 / z_antenna + 1j * w * C1)
    t = np.tan(w * np.sqrt(LINE_EPS) / common.C0 * LINE_MM * 1e-3)
    z = common.Z0 * (z + 1j * common.Z0 * t) / (common.Z0 + 1j * z * t)
    z = z + 1 / (1j * w * C2)
    return (z - common.Z0) / (z + common.Z0)


def main():
    args = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    args.add_argument("--band", choices=list(BANDS), action="append", help="default: both, one run each")
    args.add_argument("--board-length", type=float, default=80.0, help="long side of the board, mm")
    args.add_argument("--fine", type=float, default=0.3, help="largest cell across the antenna, mm")
    args.add_argument("--threads", type=int, default=4)
    args.add_argument("--out", default="taoglas_ggbla125")
    args = args.parse_args()

    freqs = np.linspace(F_LO, F_HI, 161)
    far = np.linspace(1.1e9, 1.7e9, 13)
    results, curves = {}, {}
    for band in args.band or list(BANDS):
        c_low, c_high = STAND_IN_PF[band]
        fdtd, port = build(c_low * 1e-12, c_high * 1e-12, args.board_length, args.fine)
        result = common.run(fdtd, port, freqs, args.threads, far)
        s11 = through_tuning_parts(freqs, result["z_in"])
        curve = common.db(s11)
        result["s11"] = s11
        result["dip"] = common.dip(freqs, curve)
        result["band_10db"] = common.band(freqs, curve)
        result["at_band_db"] = float(np.interp(BANDS[band], freqs, curve))
        # The data sheet's efficiency counts what the feed reflects as lost.
        result["efficiency_total"] = result["efficiency"] * (1 - np.interp(far, freqs, np.abs(s11)) ** 2)
        results[band], curves[f"our stand-in for {band}"] = result, (freqs, curve)
        sheet = np.array(PUBLISHED_EFFICIENCY)
        print(f"{band}: {result['at_band_db']:.1f} dB and "
              f"{100 * np.interp(BANDS[band], far, result['efficiency_total']):.0f} % efficiency at the band "
              f"(data sheet, 80 mm board: {np.interp(BANDS[band] / 1e6, sheet[:, 0], sheet[:, 1]):.0f} %);", end=" ")
        common.report(result)
    common.save_json(args.out + ".json", results)
    published = np.array(PUBLISHED)
    common.plot(args.out + ".png", f"Taoglas GGBLA.125.A on its {args.board_length:g} x 40 mm test board", curves,
                {"Taoglas data sheet, 80 x 40 mm": (published[:, 0] * 1e6, published[:, 1])},
                marks=[(1.164e9, 1.189e9, "L5"), (1.559e9, 1.606e9, "L1")])


if __name__ == "__main__":
    main()
