"""Reference case 2: the Taoglas GGBLA.125.A on the test boards of its data sheet.

The board copper, the cleared area and the tuning parts come from the data sheet
(SPE-19-8-045-N): sections 6 and 7 for the antenna in the middle of the long edge, sections
10.13 to 10.24 for that board with one end cut off, section 11 for the antenna in a corner,
section 12 for a smaller cleared area.
The inside of the ceramic part is not public. The part is much smaller than a wave, so all the
board sees of it is the current between its three pads.
The model therefore leaves the part out and puts a port in each place where it touches the
board: one at the feed and one across the gap from the feed pad to each end pad. The field
runs give the board alone. The part is then added by calculation, as a black box between the
pads: `--reuse` does that on the saved board of an earlier run.

The black box is the part's admittance at the two gap ports at a few frequencies, with straight
lines between them (`PART`). `--fit` fits it to the data sheet's curves of every board in
`FIT_BOARDS` at once, reflection and efficiency, from saved runs with `--radiated`. A board
with the antenna at the right end is the mirror image of the left one and needs no run. The
values belong to the grid they were fitted on.

The black box holds only where the copper next to the part is laid out as on a board of the
fit: the part also sees the copper around it through its field, not only through its pads. It
misses the smaller cleared area of section 12 (`--antenna-at shallow`), which is not in the fit.
Read a number off this model only for a layout that copies one of the fit.

An efficiency of this model carries an error that is printed with it (`doubt`). With the part
in place, waves run between it and the board that carry many times the power going in at the
feed. The efficiency is a small difference of them, and the solver's balance of power is off by
about a hundredth of what the waves carry. The error grows as the board gets shorter. A line
therefore also gives the share by the ports alone: what the board takes, which is its radiation
plus the heat in the FR4.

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
SHALLOW = {  # sections 12.13 and 12.14: cleared 6 mm deep, and only 10 mm wide below the top layer
    "clear": (-7.5, 7.5, -6.0),
    "ground_right": True,
    "stem": (-0.65, 0.65),
    "copper": EDGE["copper"],
    "bend": None,
    "links": EDGE["links"],
    "under": [(5.0, -6.0, 7.5, 0.0), (-7.5, -6.0, -5.0, 0.0)],
    "tuning": EDGE["tuning"],
}
LAYOUTS = {"centre": EDGE, "left": EDGE, "right": EDGE, "corner": CORNER, "shallow": SHALLOW}
CORNER_EDGE = 8.85                             # the right board edge of the corner layout

F_LO, F_HI = 1.0e9, 1.8e9
BANDS = {"L5": 1.17645e9, "L1": 1.57542e9}
FINE = 0.3  # largest cell across the antenna; the values of PART are fitted on this grid

# The part as a black box between its pads: its admittance at the two gap ports, which share the
# feed pad. One row per knot, straight lines between the knots, in units of 10 mS: three numbers
# (a, b, c) for the real part, [[a, 0], [b, c]] times its transpose, which can only take power,
# and three for the imaginary part (right gap, between the gaps, left gap). The right end pad
# is pin 3.
KNOTS = np.linspace(1.1e9, 1.7e9, 5)
PART = np.array([
    [0.338, 0.311, 0.257, 2.167, 0.698, 1.49],
    [0.12, -0.023, 0.158, 1.184, -0.292, 0.406],
    [-0.115, 0.001, -0.048, 1.023, -0.395, -0.111],
    [0.018, 0.051, -0.195, 1.025, -0.139, 0.243],
    [-0.058, -0.153, -0.054, 0.935, -0.145, 0.619],
])
# The boards of the data sheet that PART is fitted to, as (place, length).
FIT_BOARDS = ([("centre", n) for n in ("80", "70", "60", "50", "40")]
              + [(side, n) for side in ("left", "right") for n in ("50", "60", "70")] + [("corner", "80")])

# Read off the charts of sections 10 to 12 per antenna place and board length: MHz and dB,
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
    under = layout.get("under", [])            # ground on the bottom face only
    for x0, y0, x1, y1 in under:
        ground.AddBox([x0, y0, 0], [x1, y1, 0], priority=10)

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
        fine_lines=([clear_left, clear_right, *(x for box in under for x in box[::2])], [clear_y, *GAP_Y, 0.0], [top, top + fine]),
        hull_lines=([left, right], [BOARD_Y], np.linspace(0, top, 5)), mid=4.0,
    )
    return fdtd, ports


def part(freqs, values):
    """The admittance of the part at the two gap ports, [frequency, 2, 2] in siemens."""
    at = np.array([np.interp(freqs, KNOTS, column) for column in np.reshape(values, (len(KNOTS), 6)).T])
    lower = np.zeros((len(freqs), 2, 2))
    lower[:, 0, 0], lower[:, 1, 0], lower[:, 1, 1] = at[:3]
    imag = np.array([[at[3], at[4]], [at[4], at[5]]]).transpose(2, 0, 1)
    return (lower @ lower.transpose(0, 2, 1) + 1j * imag) * 0.01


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


def driven(result, values):
    """The board with the part between its gap ports and 1 V at the feed: its admittance matrix,
    the voltages at the three ports, the waves sent into them, and the current into the feed."""
    freqs, s = result["freq_hz"], result["s"]
    eye = np.eye(3)
    y = np.array([(eye - m) @ np.linalg.inv(eye + m) for m in s]) / common.Z0
    gaps = -np.linalg.solve(y[:, 1:, 1:] + part(freqs, values), y[:, 1:, :1])[:, :, 0]
    volts = np.concatenate([np.ones((len(freqs), 1)), gaps], axis=1)
    sent = (volts + common.Z0 * np.einsum("fij,fj->fi", y, volts)) / 2
    return y, volts, sent, y[:, 0, 0] + np.einsum("fi,fi->f", y[:, 0, 1:], gaps)


def antenna(result, values=PART, by_ports=False):
    """Puts the part between the ports of a board. Returns the impedance at the feed, and a share
    of the power going in there. A result with `radiated` gives the share that the far field
    carries away, which is what the data sheet calls efficiency. A result without it, or
    `by_ports`, gives the share that the board takes by its ports: it radiates it, less what
    the FR4 turns into heat. The part takes the rest. `doubt` says how far a share may be off."""
    freqs = result["freq_hz"]
    y, volts, sent, current = driven(result, values)
    if "radiated" in result and not by_ports:
        radiated = np.array([[np.interp(freqs, result["radiated_hz"], result["radiated"][:, i, j]) for j in range(3)]
                             for i in range(3)]).transpose(2, 0, 1)
        power = np.real(np.einsum("fi,fij,fj->f", sent.conj(), radiated, sent)) / common.Z0
    else:
        power = np.real(np.einsum("fi,fij,fj->f", volts.conj(), y, volts))
    return 1 / current, power / np.real(current)


def doubt(result, values=PART):
    """How far a share of `antenna` may be off, per frequency. The waves between the part and
    the board carry many times the power that goes in at the feed, and a share is a small
    difference of them. The solver's balance of power is off by some share of what the waves
    carry: at least by the most that the board gives back, with its radiation, over what it
    got."""
    freqs, s = result["freq_hz"], result["s"]
    left = np.eye(3) - np.einsum("fki,fkj->fij", s.conj(), s)
    if "radiated" in result:
        left = left[np.abs(freqs[:, None] - result["radiated_hz"]).argmin(axis=0)] - result["radiated"]
    off = max(0.0, -np.linalg.eigvalsh(left).min())
    _, _, sent, current = driven(result, values)
    return off * np.sum(np.abs(sent) ** 2, axis=1) / common.Z0 / np.real(current)


def with_part(result, values=PART, tuning=EDGE["tuning"]):
    """The reflection behind the tuning parts, and the share of the power sent in that the
    board radiates or, for a result without `radiated`, takes."""
    z, share = antenna(result, values)
    s11 = tuned(result["freq_hz"], z, tuning)
    return s11, (1 - np.abs(s11) ** 2) * share


def figures(result, pick, tuning=None):
    """For a report, as the mean over the frequencies `pick`: the efficiency behind `tuning`, or
    without it the share that `antenna` gives; how far it may be off; and for a result with
    `radiated` the same figure by the ports."""
    z, far = antenna(result)
    passed = 1 - np.abs(tuned(result["freq_hz"], z, tuning)) ** 2 if tuning else 1.0

    def mean(share):
        return 100 * np.mean((passed * share)[pick])
    text = f"{mean(far):.0f} % ± {mean(doubt(result)):.0f}"
    if "radiated" not in result:
        return text + " radiated or lost in the FR4"
    return text + f" radiated ({mean(antenna(result, by_ports=True)[1]):.0f} % by the ports)"


def board(place, length, out, reuse=False, radiated=False):
    """The board alone: its scattering matrix from the file of an earlier run, or from field
    runs. `place` is where the antenna sits on a board `length` long: at the centre of the long
    edge; left or right, on the board that is cut at that end and keeps 40 mm at the other; or
    in the corner layout. With `radiated`, also what the board radiates."""
    if reuse:
        result = common.load_json(out + ".json")
        if radiated and "radiated" not in result:
            raise SystemExit(f"{out}.json holds no radiated power: run it once with --radiated and without --reuse")
        return result
    length = float(length)
    board_x = {"left": (40 - length, 40.0), "right": (-40.0, length - 40),
               "corner": (CORNER_EDGE - length, CORNER_EDGE)}.get(place, (-length / 2, length / 2))
    freqs = np.linspace(F_LO, F_HI, 161)
    # A mirror symmetric board needs no run of its own for the left gap port.
    mirror = place == "centre" and not radiated
    result = common.run(lambda active: build(LAYOUTS[place], board_x, FINE, active), 3, freqs, driven=2 if mirror else None,
                        radiated_hz=freqs[20:141:5] if radiated else None)
    if mirror:
        result["s"][:, :, 2] = result["s"][:, [0, 2, 1], 1]
    common.save_json(out + ".json", result)
    return result


def mirrored(result):
    """The mirror image of a board: the two gap ports change places."""
    swap = [0, 2, 1]
    return {**result, **{key: result[key][:, swap][:, :, swap] for key in ("s", "radiated") if key in result}}


def distance(values, boards):
    """The model minus the data sheet, point by point from 1140 to 1660 MHz, for boards that map
    (place, length) to a result. 1 dB of reflection counts like 5 points of efficiency."""
    out = []
    for (place, length), result in boards.items():
        s11, share = with_part(result, values, LAYOUTS[place]["tuning"])
        for name, ours, unit in (("reflection_db", common.db(s11), 1), ("efficiency_percent", 100 * share, 5)):
            sheet = np.array(PUBLISHED[place][length][name])
            sheet = sheet[(sheet[:, 0] >= 1140) & (sheet[:, 0] <= 1660)]
            out.append((np.interp(sheet[:, 0] * 1e6, result["freq_hz"], ours) - sheet[:, 1]) / unit)
    return out


def main():
    args = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    args.add_argument("--board-length", choices=list(PUBLISHED["centre"]), default="80", help="long side of the board, mm")
    args.add_argument("--antenna-at", choices=list(PUBLISHED), default="centre",
                      help="centre of the long edge; left or right: on the board that is cut at that end "
                           "(sections 10.13 to 10.24); corner: the corner layout of section 11; "
                           "shallow: the smaller cleared area of section 12")
    args.add_argument("--radiated", action="store_true", help="also measure what the board radiates")
    args.add_argument("--reuse", action="store_true", help="no field run: the board comes from an earlier run's file")
    args.add_argument("--fit", action="store_true", help="fit the part's values to earlier runs of the boards in FIT_BOARDS")
    args.add_argument("--out", help="default: taoglas_ggbla125_LENGTH, with the place if it is not the centre")
    args = args.parse_args()
    if args.board_length not in PUBLISHED[args.antenna_at]:
        raise SystemExit(f"the data sheet has no {args.board_length} mm board with the antenna at: {args.antenna_at}")
    name = "taoglas_ggbla125_{}".format

    if args.fit:
        from scipy.optimize import least_squares
        boards = {}
        for place, length in FIT_BOARDS:
            run_of = "left" if place == "right" else place
            result = board(run_of, length, name(length) + ("" if run_of == "centre" else "_" + run_of), reuse=True, radiated=True)
            boards[place, length] = mirrored(result) if place == "right" else result
        found = least_squares(lambda values: np.concatenate(distance(values, boards)), PART.ravel(), loss="soft_l1", f_scale=2.0)
        print("board: distance to the data sheet in dB and in points of efficiency (rms), with PART and with the new fit")
        now, new = ([np.sqrt(np.mean(d ** 2)) for d in distance(values, boards)] for values in (PART, found.x))
        for i, (place, length) in enumerate(boards):
            print(f"{place} {length}: {now[2 * i]:.1f} dB, {5 * now[2 * i + 1]:.0f} points; {new[2 * i]:.1f} dB, {5 * new[2 * i + 1]:.0f} points")
        print(np.round(found.x.reshape(-1, 6), 3).tolist())
        return

    place = "" if args.antenna_at == "centre" else "_" + args.antenna_at
    out = args.out or name(args.board_length) + place
    result = board(args.antenna_at, args.board_length, out, args.reuse, args.radiated)
    freqs = result["freq_hz"]
    tuning = LAYOUTS[args.antenna_at]["tuning"]
    curve = common.db(with_part(result, tuning=tuning)[0])
    sheet = {k: np.array(v) for k, v in PUBLISHED[args.antenna_at].get(args.board_length, {}).items()}
    for band, f in BANDS.items():
        at = [np.abs(freqs - f).argmin()]
        line = f"{band}: {curve[at[0]]:.1f} dB reflected, {figures(result, at, tuning)}"
        if sheet:
            line += (f" (data sheet: {np.interp(f / 1e6, *sheet['reflection_db'].T):.1f} dB, "
                     f"{np.interp(f / 1e6, *sheet['efficiency_percent'].T):.0f} % radiated)")
        print(line)
    where = {"centre": "", "left": ", antenna at the left end", "right": ", antenna at the right end",
             "corner": ", antenna in the corner", "shallow": ", cleared area of section 12"}[args.antenna_at]
    common.plot(out + ".png", f"Taoglas GGBLA.125.A on its {args.board_length} x 40 mm test board{where}",
                {"our model": (freqs, curve)},
                {"Taoglas data sheet": (sheet["reflection_db"][:, 0] * 1e6, sheet["reflection_db"][:, 1])} if sheet else {},
                marks=[(1.164e9, 1.189e9, "L5"), (1.559e9, 1.606e9, "L1")])
    common.report(result)


if __name__ == "__main__":
    main()
