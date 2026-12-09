"""Reference case 2: the Taoglas GGBLA.125.A on the test boards of its data sheet.

The board copper, the cleared area and the tuning parts come from the data sheet
(SPE-19-8-045-N): sections 6 and 7 for the antenna in the middle of the long edge, sections
10.13 to 10.24 for that board with one end cut off, section 11 for the antenna in a corner.
The inside of the ceramic part is not public. The part is much smaller than a wave, so all the
board sees of it is the current between its three pads.
The model therefore leaves the part out and puts a port in each place where it touches the
board: one at the feed and one across the gap from the feed pad to each end pad. The field
runs give the board alone. The part is then added by calculation, as a circuit between the
pads: `--reuse` does that on the saved board of an earlier run.

The circuit is a guess that fits: from the feed pad a capacitor, a coil and a resistor in a
row to an inner node, and from that node a capacitor to each end pad. `--fit` fits its five
values to the data sheet's curves of the 80 mm and the 60 mm board (section 10) at both GNSS
bands. The boards of 70, 50 and 40 mm test them. The values belong to the grid they were
fitted on. Those boards are mirror symmetric, so the fit cannot tell which end pad has which
capacitor. The 50 mm board with one end cut off can: with the small capacitor at the left end
pad the model follows the data sheet's left and right boards, the other way round it swaps
them.

The circuit holds for the layout it was fitted on, the antenna in the middle of an edge. On the
corner layout the model misses the published curves, and no circuit between the three pads
that was tried fits both layouts with one set of values.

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
# parts from the antenna outwards, as `tuned` reads them.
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
FINE = 0.3  # largest cell across the antenna; the values of PART are fitted on this grid

# The part as a circuit: feed pad - capacitor - coil - resistor - inner node, and from the
# inner node a capacitor to the right end pad (pin 3) and one to the left (pin 2). In pF, nH,
# ohm, pF, pF.
PART = (2.66, 3.68, 1.28, 2.17, 0.72)
FIT_BOARDS = ("80", "60")

# Read off the charts of sections 10 and 11 per antenna place and board length: MHz and dB,
# MHz and %.
PUBLISHED = json.load(open(os.path.join(os.path.dirname(__file__), "taoglas_ggbla125_published.json")))


def build(layout, board_x, fine, active):
    """The board without the part, from `board_x[0]` to `board_x[1]` along x. Port 1 is the
    feed, port 2 the gap to the right end pad, port 3 the gap to the left one; `active` (0 to 2)
    is the driven one."""
    left, right = board_x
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


def part(w, values):
    """What the part lets through at the two gap ports, which share the feed pad."""
    feed_c, feed_l, feed_r, right_c, left_c = values
    feed = 1 / (feed_r + 1j * w * feed_l * 1e-9 + 1 / (1j * w * feed_c * 1e-12))
    right, left = 1j * w * right_c * 1e-12, 1j * w * left_c * 1e-12
    total = feed + right + left
    to_right, to_left, across = feed * right / total, feed * left / total, right * left / total
    return np.moveaxis(np.array([[to_right + across, -across], [-across, to_left + across]]), 2, 0)


def tuned(freqs, z, tuning):
    """The reflection a test cable sees: the antenna `z` behind its tuning parts, listed from
    the antenna outwards. ("C across", farad) and ("L across", henry) lie from the feed to
    ground, ("C in line", farad) and ("L in line", henry) in the feed, and ("line", mm, eps) is
    a piece of 50 ohm line."""
    w = 2 * np.pi * freqs
    for kind, value, *more in tuning:
        if kind == "line":
            t = np.tan(w * np.sqrt(more[0]) / common.C0 * value * 1e-3)
            z = common.Z0 * (z + 1j * common.Z0 * t) / (common.Z0 + 1j * z * t)
            continue
        own = 1j * w * value if kind[0] == "L" else 1 / (1j * w * value)
        z = 1 / (1 / z + 1 / own) if kind.endswith("across") else z + own
    return (z - common.Z0) / (z + common.Z0)


def antenna(result, values=PART):
    """Puts the part between the ports of a board. Returns the impedance at the feed, and the
    share of the power going in there that the board takes: it radiates it, less what the FR4
    turns into heat. The part takes the rest. A result with `radiated` gives the radiated share
    alone, which is what the data sheet calls efficiency."""
    freqs, s = result["freq_hz"], result["s"]
    eye = np.eye(3)
    y = np.array([(eye - m) @ np.linalg.inv(eye + m) for m in s]) / common.Z0
    # For 1 V at the feed: the voltages across the two gaps, and the current into the feed.
    gaps = -np.linalg.solve(y[:, 1:, 1:] + part(2 * np.pi * freqs, values), y[:, 1:, :1])[:, :, 0]
    volts = np.concatenate([np.ones((len(freqs), 1)), gaps], axis=1)
    current = y[:, 0, 0] + np.einsum("fi,fi->f", y[:, 0, 1:], gaps)
    taken = np.real(np.einsum("fi,fij,fj->f", volts.conj(), y, volts))
    if "radiated" in result:
        # The radiated part of what the board takes changes slowly with frequency.
        at = np.abs(freqs[:, None] - result["radiated_hz"]).argmin(axis=0)
        sent = (volts[at] + common.Z0 * np.einsum("fij,fj->fi", y[at], volts[at])) / 2
        out = np.real(np.einsum("fi,fij,fj->f", sent.conj(), result["radiated"], sent)) / common.Z0
        taken = taken * np.interp(freqs, result["radiated_hz"], out / taken[at])
    return 1 / current, taken / np.real(current)


def with_part(result, values=PART, tuning=EDGE["tuning"]):
    """The reflection behind the tuning parts, and the share of the power sent in that the
    board takes or, for a result with `radiated`, radiates."""
    z, share = antenna(result, values)
    s11 = tuned(result["freq_hz"], z, tuning)
    return s11, (1 - np.abs(s11) ** 2) * share


def board(place, length, out, reuse=False, radiated=False):
    """The board alone: its scattering matrix from the file of an earlier run, or from field
    runs. `place` is where the antenna sits on a board `length` long: at the centre of the long
    edge; left or right, on the board that is cut at that end and keeps 40 mm at the other; or
    in the corner layout. With `radiated`, also what the board radiates."""
    if reuse:
        return common.load_json(out + ".json")
    length = float(length)
    layout = CORNER if place == "corner" else EDGE
    board_x = {"centre": (-length / 2, length / 2), "left": (40 - length, 40.0), "right": (-40.0, length - 40),
               "corner": (CORNER_EDGE - length, CORNER_EDGE)}[place]
    freqs = np.linspace(F_LO, F_HI, 161)
    # A mirror symmetric board needs no run of its own for the left gap port.
    mirror = place == "centre" and not radiated
    result = common.run(lambda active: build(layout, board_x, FINE, active), 3, freqs, driven=2 if mirror else None,
                        radiated_hz=freqs[20:141:5] if radiated else None)
    if mirror:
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
        s11, share = with_part(result, values)
        for name, ours, unit, cap in (("reflection_db", common.db(s11), 1, 6),
                                      ("efficiency_percent", 100 * share, 5, 30)):
            sheet = np.array(PUBLISHED["centre"][length][name])
            off = np.abs(np.interp(sheet[:, 0] * 1e6, freqs, ours) - sheet[:, 1])
            total += list((np.minimum(off, cap) / unit) ** 2)
    return float(np.mean(total))


def main():
    args = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    args.add_argument("--board-length", choices=list(PUBLISHED["centre"]), default="80", help="long side of the board, mm")
    args.add_argument("--antenna-at", choices=list(PUBLISHED), default="centre",
                      help="centre of the long edge; left or right: on the board that is cut at that end "
                           "(sections 10.13 to 10.24); corner: the corner layout of section 11")
    args.add_argument("--radiated", action="store_true", help="also measure what the board radiates")
    args.add_argument("--reuse", action="store_true", help="no field run: the board comes from an earlier run's file")
    args.add_argument("--fit", action="store_true", help="fit the part's values to earlier runs of two boards")
    args.add_argument("--out", help="default: taoglas_ggbla125_LENGTH, with the place if it is not the centre")
    args = args.parse_args()
    name = "taoglas_ggbla125_{}".format

    if args.fit:
        from scipy.optimize import minimize
        boards = {length: board("centre", length, name(length), reuse=True) for length in FIT_BOARDS}
        found = minimize(misfit, PART, args=(boards,), method="Nelder-Mead",
                         options={"xatol": 1e-4, "fatol": 1e-6, "maxiter": 5000})
        print(f"misfit {misfit(PART, boards):.3f} with PART, {found.fun:.3f} with {np.round(found.x, 2).tolist()}")
        return

    place = "" if args.antenna_at == "centre" else "_" + args.antenna_at
    out = args.out or name(args.board_length) + place
    result = board(args.antenna_at, args.board_length, out, args.reuse, args.radiated)
    freqs = result["freq_hz"]
    layout = CORNER if args.antenna_at == "corner" else EDGE
    s11, share = with_part(result, tuning=layout["tuning"])
    curve = common.db(s11)
    what = "radiated" if "radiated" in result else "radiated or lost in the FR4"
    sheet = {k: np.array(v) for k, v in PUBLISHED[args.antenna_at].get(args.board_length, {}).items()}
    for band, f in BANDS.items():
        line = f"{band}: {np.interp(f, freqs, curve):.1f} dB reflected, {100 * np.interp(f, freqs, share):.0f} % {what}"
        if sheet:
            line += (f" (data sheet: {np.interp(f / 1e6, *sheet['reflection_db'].T):.1f} dB, "
                     f"{np.interp(f / 1e6, *sheet['efficiency_percent'].T):.0f} % radiated)")
        print(line)
    where = {"centre": "", "left": ", antenna at the left end", "right": ", antenna at the right end",
             "corner": ", antenna in the corner"}[args.antenna_at]
    common.plot(out + ".png", f"Taoglas GGBLA.125.A on its {args.board_length} x 40 mm test board{where}",
                {"our model": (freqs, curve)},
                {"Taoglas data sheet": (sheet["reflection_db"][:, 0] * 1e6, sheet["reflection_db"][:, 1])} if sheet else {},
                marks=[(1.164e9, 1.189e9, "L5"), (1.559e9, 1.606e9, "L1")])
    common.report(result)


if __name__ == "__main__":
    main()
