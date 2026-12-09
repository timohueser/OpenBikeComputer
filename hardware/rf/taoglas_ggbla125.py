"""Reference case 2: the Taoglas GGBLA.125.A on the test boards of its data sheet.

The board copper, the cleared area and the tuning parts come from the data sheet
(SPE-19-8-045-N): sections 6 and 7 for the antenna in the middle of the long edge, sections
10.13 to 10.24 for that board with one end cut off, section 11 for the antenna in a corner.
The inside of the ceramic part is not public. The part is much smaller than a wave, so all the
board sees of it is the current between its three pads. The model therefore leaves the part
out and puts a port in each place where it touches the board: one at the feed and one across
the gap from the feed pad to each end pad. One run per port gives the board alone. The part is
then added by calculation, as a circuit between the pads, so a different guess of the part
costs no new run.

The circuit is a guess that fits: from the feed pad a capacitor, a coil and a resistor in a
row to an inner node, and from that node a capacitor to each end pad. Its five values are
fitted to the data sheet's curves of the 80 mm and the 60 mm board (section 10) at both GNSS
bands. The boards of 70, 50 and 40 mm test it. That board is mirror symmetric, so it cannot
tell which end pad has which capacitor. The boards with one end cut off can: with the small
capacitor at the left end pad the model follows the data sheet's left and right boards, the
other way round it swaps them.

Assumed, because the data sheet does not say: the board is 1.6 mm FR4.
"""

import argparse
import json
import os

import numpy as np

import common

# Millimetres. x runs along the long board edge from the middle of the antenna, as the data
# sheet draws it, y from that edge into the board (negative), z from the bottom of the board
# upwards.
BOARD_Y, BOARD_T = -40.0, 1.6
PAD_TOP, PAD_BOTTOM = -0.35, -3.25
FEED_PAD = (-3.05, PAD_BOTTOM, 3.05, PAD_TOP)
END_PAD = (3.95, PAD_BOTTOM, 5.30, PAD_TOP)    # right; left mirrors
GAP_Y = (-2.30, -1.30)                         # where the gap ports sit
FR4_EPS, FR4_LOSS = 4.4, 0.02

# The two layouts of the data sheet. `clear` is the cleared area (x from, x to, y down to),
# `stem` the feed trace from the feed pad to the edge of the cleared area, `copper` the rest of
# the end pads, `links` the 0 ohm parts from the end pads to ground. `tuning` lists the tuning
# parts from the antenna outwards, as `common.tuned` reads them.
EDGE = {  # sections 7.2 to 7.6; ground on both sides of the cleared area
    "clear": (-7.5, 7.5, -10.15),
    "ground_right": True,
    "stem": (-0.65, 0.65),
    "copper": [(3.95, -1.35, 7.00, PAD_TOP), (-7.00, -1.35, -3.95, PAD_TOP)],
    "bend": None,
    "links": [(6.80, -1.10, 7.70, -0.60), (-7.70, -1.10, -6.80, -0.60)],
    "tuning": [("C across", 1.2e-12), ("line", 3.0, 2.9), ("C in line", 3.9e-12)],
}
CORNER = {  # sections 11.12 to 11.14; the board ends 0.35 mm right of the cleared area
    "clear": (-6.8, 8.5, -10.30),
    "ground_right": False,
    "stem": (0.55, 1.85),
    # Left a stub towards the ground; right a trace round the corner and down to the ground.
    "copper": [(-6.30, -1.35, -5.30, PAD_TOP), (5.30, -1.35, 7.00, PAD_TOP), (7.50, -9.80, 8.50, -1.85)],
    "bend": (7.00, -1.85, 0.5, 1.5),            # quarter ring: centre, inner and outer radius
    "links": [(-6.90, -1.10, -6.20, -0.60), (7.75, -10.40, 8.25, -9.70)],
    "tuning": [("L across", 3.9e-9), ("C in line", 10e-12), ("C across", 4.3e-12), ("C in line", 47e-12)],
}
CORNER_EDGE = 8.85                             # the right board edge of the corner layout

F_LO, F_HI = 1.0e9, 1.8e9
BANDS = {"L5": 1.17645e9, "L1": 1.57542e9}

# The part as a circuit: feed pad - FEED_C - FEED_L - FEED_R - inner node, and from the inner
# node END_C[0] to the right end pad (pin 3) and END_C[1] to the left one (pin 2).
FEED_C, FEED_L, FEED_R = 2.67e-12, 3.67e-9, 1.28
END_C = (2.17e-12, 0.72e-12)

# Read off the charts of section 10 per board length: MHz and dB, MHz and %.
PUBLISHED = json.load(open(os.path.join(os.path.dirname(__file__), "taoglas_ggbla125_published.json")))


def build(layout, board, fine, active):
    """The board without the part, from `board[0]` to `board[1]` along x. Port 1 is the feed,
    port 2 the gap to the right end pad, port 3 the gap to the left one; `active` (0 to 2) is
    the driven one."""
    left, right = board
    clear_left, clear_right, clear_y = layout["clear"]
    fdtd, csx = common.new_model(F_LO, F_HI)
    top = BOARD_T

    fr4 = common.lossy(csx, "fr4", FR4_EPS, FR4_LOSS, 1.4e9)
    fr4.AddBox([left, BOARD_Y, 0], [right, 0, top], priority=1)

    # Top and bottom copper are joined by vias all around: one block of metal.
    ground = csx.AddMetal("ground")
    ground.AddBox([left, BOARD_Y, 0], [clear_left, 0, top], priority=10)
    ground.AddBox([clear_left, BOARD_Y, 0], [right, clear_y, top], priority=10)
    if layout["ground_right"]:
        ground.AddBox([clear_right, BOARD_Y, 0], [right, 0, top], priority=10)

    # The feed port fills one cell between the ground edge and the start of the feed trace.
    stem_left, stem_right = layout["stem"]
    trace_start = clear_y + 2 * fine / 3
    pads = csx.AddMetal("pads")
    for x0, y0, x1, y1 in [FEED_PAD, (stem_left, trace_start, stem_right, PAD_BOTTOM), END_PAD,
                           (-END_PAD[2], END_PAD[1], -END_PAD[0], END_PAD[3]), *layout["copper"]]:
        pads.AddBox([x0, y0, top], [x1, y1, top], priority=10)
    if layout["bend"]:
        x, y, inner, outer = layout["bend"]
        arc = np.linspace(0, np.pi / 2, 13)
        common.sheet(pads, [(x + outer * np.sin(a), y + outer * np.cos(a)) for a in arc]
                     + [(x + inner * np.sin(a), y + inner * np.cos(a)) for a in arc[::-1]], top)
    links = csx.AddMetal("links")
    for x0, y0, x1, y1 in layout["links"]:
        links.AddBox([x0, y0, top], [x1, y1, top], priority=10)
    ports = [fdtd.AddLumpedPort(1, common.Z0, [stem_left, clear_y, top], [stem_right, clear_y + fine, top],
                                "y", float(active == 0), priority=5)]
    for number, side in ((2, 1), (3, -1)):
        # From the grid line inside the end pad to the one inside the feed pad.
        ports.append(fdtd.AddLumpedPort(
            number, common.Z0, [side * (END_PAD[0] + fine / 3), GAP_Y[0], top],
            [side * (FEED_PAD[2] - fine / 3), GAP_Y[1], top], "x", float(active == number - 1), priority=5))

    common.mesh(
        fdtd, csx, F_LO, F_HI, pads, fine,
        fine_lines=([clear_left, clear_right], [clear_y, *GAP_Y, 0.0], [top, top + fine]),
        hull_lines=([left, right], [BOARD_Y], np.linspace(0, top, 5)), mid=4.0,
    )
    return fdtd, ports


def part(w):
    """What the part lets through at the two gap ports, which share the feed pad."""
    feed = 1 / (FEED_R + 1j * w * FEED_L + 1 / (1j * w * FEED_C))
    right, left = 1j * w * END_C[0], 1j * w * END_C[1]
    total = feed + right + left
    to_right, to_left, across = feed * right / total, feed * left / total, right * left / total
    return np.moveaxis(np.array([[to_right + across, -across], [-across, to_left + across]]), 2, 0)


def antenna(freqs, s):
    """Puts the part between the ports of the board `s`. Returns the impedance at the feed, and
    the share of the power going in there that reaches the board: the board radiates it, less
    a few percent that the FR4 takes. The rest is lost in the part."""
    eye = np.eye(3)
    y = np.array([(eye - m) @ np.linalg.inv(eye + m) for m in s]) / common.Z0
    # For 1 V at the feed: the voltages across the two gaps, and the current into the feed.
    gaps = -np.linalg.solve(y[:, 1:, 1:] + part(2 * np.pi * freqs), y[:, 1:, :1])[:, :, 0]
    volts = np.concatenate([np.ones((len(freqs), 1)), gaps], axis=1)
    current = y[:, 0, 0] + np.einsum("fi,fi->f", y[:, 0, 1:], gaps)
    return 1 / current, np.real(np.einsum("fi,fij,fj->f", volts.conj(), y, volts)) / np.real(current)


def with_part(freqs, s, tuning):
    """The reflection behind the tuning parts, and the efficiency: the share of the power sent
    in that reaches the board."""
    z, in_board = antenna(freqs, s)
    s11 = common.tuned(freqs, z, tuning)
    return s11, np.clip((1 - np.abs(s11) ** 2) * in_board, 0, 1)


def main():
    args = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    args.add_argument("--board-length", choices=["80", "70", "60", "50", "40"], default="80",
                      help="long side of the board, mm")
    args.add_argument("--antenna-at", choices=list(PUBLISHED), default="centre",
                      help="centre of the long edge; left or right: 40 mm from that end's far end, with this "
                           "end cut (sections 10.13 to 10.24); corner: the corner layout of section 11")
    args.add_argument("--fine", type=float, default=0.3, help="largest cell across the antenna, mm")
    args.add_argument("--threads", type=int, default=4)
    args.add_argument("--out", default="taoglas_ggbla125")
    args = args.parse_args()

    length = float(args.board_length)
    layout = CORNER if args.antenna_at == "corner" else EDGE
    board = {"centre": (-length / 2, length / 2), "left": (40 - length, 40.0), "right": (-40.0, length - 40),
             "corner": (CORNER_EDGE - length, CORNER_EDGE)}[args.antenna_at]
    freqs = np.linspace(F_LO, F_HI, 161)
    result = common.run(lambda active: build(layout, board, args.fine, active), 3, freqs, args.threads)
    s11, efficiency = with_part(freqs, result["s"], layout["tuning"])
    curve = common.db(s11)
    result["s11"], result["efficiency"] = s11, efficiency
    sheet = {k: np.array(v) for k, v in PUBLISHED[args.antenna_at][args.board_length].items()}
    for band, f in BANDS.items():
        print(f"{band}: {np.interp(f, freqs, curve):.1f} dB reflected and {100 * np.interp(f, freqs, efficiency):.0f} % "
              f"efficiency (data sheet: {np.interp(f / 1e6, *sheet['reflection_db'].T):.1f} dB, "
              f"{np.interp(f / 1e6, *sheet['efficiency_percent'].T):.0f} %)")
    common.save_json(args.out + ".json", result)
    where = {"centre": "", "left": ", antenna at the left end", "right": ", antenna at the right end",
             "corner": ", antenna in the corner"}[args.antenna_at]
    common.plot(args.out + ".png", f"Taoglas GGBLA.125.A on its {args.board_length} x 40 mm test board{where}",
                {"our model": (freqs, curve)},
                {"Taoglas data sheet": (sheet["reflection_db"][:, 0] * 1e6, sheet["reflection_db"][:, 1])},
                marks=[(1.164e9, 1.189e9, "L5"), (1.559e9, 1.606e9, "L1")])
    common.report(result)


if __name__ == "__main__":
    main()
