"""Reference case 2: the Taoglas GGBLA.125.A on the test boards of its data sheet.

The board copper, the cleared area and the three tuning parts come from the data sheet
(SPE-19-8-045-N, sections 6 and 7). The inside of the ceramic part is not public. The part is
much smaller than a wave, so all the board sees of it is the current between its three pads.
The model therefore leaves the part out and puts a port in each place where it touches the
board: one at the feed and one across the gap from the feed pad to each end pad. The field
runs give the board alone. The part is then added by calculation, as a circuit between the
pads: `--reuse` does that on the saved board of an earlier run.

The circuit is a guess that fits: from the feed pad a capacitor, a coil and a resistor in a
row to an inner node, and from that node a capacitor to each end pad. `--fit` fits its five
values to the data sheet's curves of the 80 mm and the 60 mm board (section 10) at both GNSS
bands. The boards of 70, 50 and 40 mm test them. The values belong to the grid they were
fitted on. The test board is mirror symmetric, so the fit cannot tell which end pad has which
capacitor.

Assumed, because the data sheet does not say: the board is 1.6 mm FR4.
"""

import argparse
import json
import os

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
GAP_Y = (-2.30, -1.30)                         # where the gap ports sit
FR4_EPS, FR4_LOSS = 4.4, 0.02

# Tuning parts of the data sheet: C1 across the feed where it leaves the cleared area, then
# LINE_MM of 50 ohm line, then C2 in line.
C1, C2, LINE_MM, LINE_EPS = 1.2e-12, 3.9e-12, 3.0, 2.9

F_LO, F_HI = 1.0e9, 1.8e9
BANDS = {"L5": 1.17645e9, "L1": 1.57542e9}
FINE = 0.3  # largest cell across the antenna; the values of PART are fitted on this grid

# The part as a circuit: feed pad - capacitor - coil - resistor - inner node, and from the
# inner node a capacitor to the right end pad and one to the left. In pF, nH, ohm, pF, pF.
PART = (2.66, 3.68, 1.28, 0.72, 2.17)
FIT_BOARDS = ("80", "60")

# Read off the charts of section 10 per board length: MHz and dB, MHz and %.
PUBLISHED = json.load(open(os.path.join(os.path.dirname(__file__), "taoglas_ggbla125_published.json")))


def build(board_length, fine, active):
    """The board without the part. Port 1 is the feed, port 2 the gap to the right end pad,
    port 3 the gap to the left one; `active` (0 to 2) is the driven one."""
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

    # The feed port fills one cell between the ground edge and the start of the feed trace.
    trace_start = CLEAR_Y + 2 * fine / 3
    pads = csx.AddMetal("pads")
    pads.AddBox([FEED_PAD[0], FEED_PAD[1], top], [FEED_PAD[2], FEED_PAD[3], top], priority=10)
    pads.AddBox([-FEED_TRACE_HALF, trace_start, top], [FEED_TRACE_HALF, PAD_BOTTOM, top], priority=10)
    ports = [fdtd.AddLumpedPort(1, common.Z0, [-FEED_TRACE_HALF, CLEAR_Y, top],
                                [FEED_TRACE_HALF, CLEAR_Y + fine, top], "y", float(active == 0), priority=5)]
    links = csx.AddMetal("links")
    for number, side in ((2, 1), (3, -1)):
        for x0, y0, x1, y1 in SIDE_PAD:
            pads.AddBox([side * x0, y0, top], [side * x1, y1, top], priority=10)
        links.AddBox([side * LINK[0], LINK[1], top], [side * LINK[2], LINK[3], top], priority=10)
        # From the grid line inside the end pad to the one inside the feed pad.
        ports.append(fdtd.AddLumpedPort(
            number, common.Z0, [side * (SIDE_PAD[0][0] + fine / 3), GAP_Y[0], top],
            [side * (FEED_PAD[2] - fine / 3), GAP_Y[1], top], "x", float(active == number - 1), priority=5))

    common.mesh(
        fdtd, csx, F_LO, F_HI, pads, fine,
        fine_lines=([-CLEAR_X, CLEAR_X], [CLEAR_Y, *GAP_Y, 0.0], [top, top + fine]),
        hull_lines=([-board_x, board_x], [BOARD_Y], np.linspace(0, top, 5)), mid=4.0,
    )
    return fdtd, ports


def part(w, values):
    """What the part lets through at the two gap ports, which share the feed pad."""
    feed_c, feed_l, feed_r, right_c, left_c = values
    feed = 1 / (feed_r + 1j * w * feed_l * 1e-9 + 1 / (1j * w * feed_c * 1e-12))
    right, left = 1j * w * right_c * 1e-12, 1j * w * left_c * 1e-12
    total = feed + right + left
    to_right, to_left, across = feed * right / total, feed * left / total, right * left / total
    return np.moveaxis(np.array([[to_right + across, -across], [-across, to_left + across]]), 2, 0)


def through_tuning_parts(freqs, z_antenna):
    """The reflection a test cable sees: the antenna behind C1, the line and C2."""
    w = 2 * np.pi * freqs
    z = 1 / (1 / z_antenna + 1j * w * C1)
    t = np.tan(w * np.sqrt(LINE_EPS) / common.C0 * LINE_MM * 1e-3)
    z = common.Z0 * (z + 1j * common.Z0 * t) / (common.Z0 + 1j * z * t)
    z = z + 1 / (1j * w * C2)
    return (z - common.Z0) / (z + common.Z0)


def with_part(freqs, s, values=PART):
    """Puts the part between the ports of the board `s`. Returns the reflection behind the
    tuning parts, and the share of the power sent in that the board takes: it radiates it, less
    what the FR4 turns into heat. The data sheet's efficiency is the radiated share alone."""
    eye = np.eye(3)
    y = np.array([(eye - m) @ np.linalg.inv(eye + m) for m in s]) / common.Z0
    # For 1 V at the feed: the voltages across the two gaps, and the current into the feed.
    gaps = -np.linalg.solve(y[:, 1:, 1:] + part(2 * np.pi * freqs, values), y[:, 1:, :1])[:, :, 0]
    volts = np.concatenate([np.ones((len(freqs), 1)), gaps], axis=1)
    current = y[:, 0, 0] + np.einsum("fi,fi->f", y[:, 0, 1:], gaps)
    in_board = np.real(np.einsum("fi,fij,fj->f", volts.conj(), y, volts)) / np.real(current)
    s11 = through_tuning_parts(freqs, 1 / current)
    return s11, (1 - np.abs(s11) ** 2) * in_board


def board(length, out, reuse):
    """The board alone: its scattering matrix from the file of an earlier run, or from field
    runs. The board is mirror symmetric, so the left gap port needs no run of its own."""
    if reuse:
        result = json.load(open(out + ".json"))
        s = np.array(result["s"])
        result["freq_hz"], result["s"] = np.array(result["freq_hz"]), s[..., 0] + 1j * s[..., 1]
        return result
    freqs = np.linspace(F_LO, F_HI, 161)
    result = common.run(lambda active: build(float(length), FINE, active), 3, freqs, driven=2)
    result["s"][:, :, 2] = result["s"][:, [0, 2, 1], 1]
    common.save_json(out + ".json", result)
    return result


def misfit(values, boards):
    """Mean squared distance to the data sheet from 1100 to 1700 MHz. 1 dB of reflection counts
    like 5 points of efficiency; one point counts for 6 dB or 30 points at most."""
    if min(values) <= 0:
        return 1e9
    total = []
    for length, result in boards.items():
        freqs = result["freq_hz"]
        s11, share = with_part(freqs, result["s"], values)
        for name, ours, unit, cap in (("reflection_db", common.db(s11), 1, 6),
                                      ("efficiency_percent", 100 * share, 5, 30)):
            sheet = np.array(PUBLISHED[length][name])
            off = np.abs(np.interp(sheet[:, 0] * 1e6, freqs, ours) - sheet[:, 1])
            total += list((np.minimum(off, cap) / unit) ** 2)
    return float(np.mean(total))


def main():
    args = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    args.add_argument("--board-length", choices=list(PUBLISHED), default="80", help="long side of the board, mm")
    args.add_argument("--reuse", action="store_true", help="no field run: the board comes from an earlier run's file")
    args.add_argument("--fit", action="store_true", help="fit the part's values to earlier runs of two boards")
    args.add_argument("--out", help="default: taoglas_ggbla125_LENGTH")
    args = args.parse_args()
    name = "taoglas_ggbla125_{}".format

    if args.fit:
        from scipy.optimize import minimize
        boards = {length: board(length, name(length), True) for length in FIT_BOARDS}
        found = minimize(misfit, PART, args=(boards,), method="Nelder-Mead",
                         options={"xatol": 1e-4, "fatol": 1e-6, "maxiter": 5000})
        print(f"misfit {misfit(PART, boards):.3f} with PART, {found.fun:.3f} with {np.round(found.x, 2).tolist()}")
        return

    out = args.out or name(args.board_length)
    result = board(args.board_length, out, args.reuse)
    freqs = result["freq_hz"]
    s11, share = with_part(freqs, result["s"])
    curve = common.db(s11)
    sheet = {k: np.array(v) for k, v in PUBLISHED[args.board_length].items()}
    for band, f in BANDS.items():
        print(f"{band}: {np.interp(f, freqs, curve):.1f} dB reflected, {100 * np.interp(f, freqs, share):.0f} % "
              f"radiated or lost in the FR4 (data sheet: {np.interp(f / 1e6, *sheet['reflection_db'].T):.1f} dB, "
              f"{np.interp(f / 1e6, *sheet['efficiency_percent'].T):.0f} % radiated)")
    common.plot(out + ".png", f"Taoglas GGBLA.125.A on its {args.board_length} x 40 mm test board",
                {"our model": (freqs, curve)},
                {"Taoglas data sheet": (sheet["reflection_db"][:, 0] * 1e6, sheet["reflection_db"][:, 1])},
                marks=[(1.164e9, 1.189e9, "L5"), (1.559e9, 1.606e9, "L1")])
    common.report(result)


if __name__ == "__main__":
    main()
