"""Screen two candidate In5 separations on OBC_PCB with Python 3 and NumPy.

    obc exec python3 -B hardware/rf/layout_comparison.py

Two independent 3 mm parallel sections, in board.py coordinates (mm, y up).
Run +5V_DISP (0.4 mm) south towards J6 east of GNSS_RF_IN (x=-8.77,
y=-3 to -6), outside the GNSS inner feed reservation. Separately, run it
towards J1 west of +3V2_GPS (x=0.8, y=-1 to -4). The U1 end is north in
both. Only the edge gap changes. Coordinates illustrate the sections,
which are uniform cross-sections, independent of placement.

These are local quasi-TEM sensitivities. In4 and In6 are continuous, with
ideal local returns and 0.5 mm of grounded In5 copper 0.15 mm outside
the pair. Neither gap fits a 0.15 mm pour with two 0.15 mm clearances.
Verify impedance after refill. No vias, slots, pads, loss, shield, antenna,
matching, shared rail impedance or receiver model.
"""

import os
from pathlib import Path

if __name__ == "__main__":
    os.environ.setdefault("OPENBLAS_NUM_THREADS", "1")  # many small column solves

import numpy as np

from board import _all, _one, _parse

PCB = Path(__file__).resolve().parents[1] / "projects/OBC_PCB/OBC_PCB.kicad_pcb"
EPS0, C0 = 8.8541878128e-12, 299792458
LENGTH = 3e-3  # m


def stack():
    layers = _all(_one(_one(_parse(PCB.read_text()), "setup"), "stackup"), "layer")
    i = next(i for i, layer in enumerate(layers) if layer[1] == "In5.Cu")
    if (layers[i-2][1], layers[i+2][1]) != ("In4.Cu", "In6.Cu"):
        raise ValueError("expected In5 between In4 and In6")
    top, copper, bottom = layers[i-1:i+2]
    return (np.array([float(_one(layer, "thickness")[1]) for layer in (top, copper, bottom)]),
            [float(_one(layer, "epsilon_r")[1]) for layer in (top, bottom)])


def capacitance(heights, er, width, gap, step):
    """Finite-volume electrostatics. Reduce the grid to two terminals (F/m).

    Each rectangular cell contributes epsilon * edge length / spacing to
    each pair of opposite faces, split between the two parallel edges.
    Keep just the last vertical column and the two trace voltages, eliminating
    the previous column by charge balance. The outer side walls have zero flux.
    """
    nz = np.ceil(heights / step).astype(int)
    dz = np.repeat(heights / nz, nz)
    # Prepreg fills the etched spaces alongside the inner copper.
    eps = np.repeat([er[0], er[0], er[1]], nz)
    n = len(dz) - 1  # both reference planes fixed at zero
    vertical = np.diff(np.eye(n + 2), axis=0)[:, 1:-1]
    vertical = vertical.T @ ((eps / dz)[:, None] * vertical)
    lateral = (eps[:-1] * dz[:-1] + eps[1:] * dz[1:]) / 2
    metal = slice(nz[0] - 1, nz[0] + nz[1])

    spans = np.array([0.5, 0.15, width, gap, 0.4, 0.15, 0.5])
    counts = np.ceil(spans / step).astype(int)
    dx = np.repeat(spans / counts, counts)
    cell_width = np.convolve(dx, [0.5, 0.5])
    conductor = np.full(len(dx) + 1, -1)
    edges = np.r_[0, counts.cumsum()]
    for k, net in ((0, 0), (2, 1), (4, 2), (6, 0)):
        conductor[edges[k]:edges[k+1]+1] = net
    # Keep both traces first, then the current column, then the next one.
    reduced = np.zeros((2 + n, 2 + n))
    old = slice(2, 2 + n)
    new = slice(2 + n, None)
    for i, net in enumerate(conductor):
        last = i == len(dx)
        a = reduced
        if not last:
            a = np.zeros((2 + 2*n, 2 + 2*n))
            a[:2+n, :2+n] = reduced
            g = np.diag(lateral / dx[i])
            a[old, old] += g
            a[new, new] = g
            a[new, old] = a[old, new] = -g
        a[old, old] += vertical * cell_width[i]
        free = np.arange(2, 2+n)
        if net >= 0:
            # Tie all nodes in the copper to ground (0) or to a trace (1, 2).
            nodes = free[metal]
            if net:
                a[net-1, :] += a[nodes, :].sum(axis=0)
                a[:, net-1] += a[:, nodes].sum(axis=1)
            free = np.delete(free, metal)
        keep = np.r_[:2, 2+n:len(a)]
        cross = a[np.ix_(free, keep)]
        reduced = a[np.ix_(keep, keep)] - cross.T @ np.linalg.solve(a[np.ix_(free, free)], cross)
    return EPS0 * reduced


def pickup(c, l, hz, near_y, far_z, amps):
    """Near-end victim voltage for a Norton drive on the neighbouring line.

    Integrate the lossless coupled line backwards in eight midpoint steps.
    At the far end V = Z I. At the near end I + Y V = injected current.
    """
    zero = np.zeros((2, 2))
    half = 1j * np.pi * hz * LENGTH / 8 * np.block([[zero, l], [c, zero]])
    step = np.linalg.solve(np.eye(4) - half, np.eye(4) + half)
    v, i = np.split(np.linalg.matrix_power(step, 8) @ np.vstack([np.diag(far_z), np.eye(2)]), 2)
    return abs((v @ np.linalg.solve(i + np.diag(near_y) @ v, [0, amps]))[0])


def sections(heights, er, width):
    for step in (0.010, 0.005):
        for label, gap in (("A", 0.18), ("B", 0.40)):
            c = capacitance(heights, er, width, gap, step)
            # In vacuum all TEM modes travel at c0, so L C_vac = I / c0^2.
            vacuum = capacitance(heights, [1, 1], width, gap, step)
            l = np.linalg.inv(vacuum) / C0**2
            row = (f"{label} {gap:6.2f} {step*1e3:8g} "
                   f"{-c[0, 1]*LENGTH*1e15:7.2f} {l[0, 1]*LENGTH*1e12:7.2f}")
            yield row, c, l


def rf(c, l, hz):
    return pickup(c, l, hz, [1/50, 1/50], [50, 50], 2/50)


def supply(c, l, hz):
    # C28 + C29 nominal, estimated common ESR/ESL. Far end stands
    # for the remaining line and U11. Display load is a test shunt.
    jw = 2j * np.pi * hz
    decoupling = 0.02 + jw*0.5e-9 + 1/(jw*2.3e-6)
    return pickup(c, l, hz, [1/decoupling, 0], [0.1 + jw*3e-9, 0.1], 1)


def main():
    heights, er = stack()
    print(f"In4–In5–In6 dielectric/Cu/dielectric {heights} mm, Dk {er}")
    print("3 mm parallel to +5V_DISP, ideal local ground, candidate sections only")
    print("GNSS_RF_IN (0.1135 mm), near end dB re 1 V incident, 50 ohm ports")
    print("  gap mm  grid um   Cm fF    M pH   L5 1176.45 MHz   L1 1575.42 MHz")
    for row, c, l in sections(heights, er, 0.1135):
        # Electrically short limit for matched ports. At 1 MHz the relative
        # magnitude correction is of order (2 pi f * delay)^2, below 1 ppm.
        short = np.pi * 1e6 * LENGTH * (l[0, 1]/50 - 50*c[0, 1])
        np.testing.assert_allclose(rf(c, l, 1e6), short, rtol=1e-6)
        db = 20 * np.log10([rf(c, l, f) for f in (1176.45e6, 1575.42e6)])
        print(f"{row} {db[0]:15.2f} {db[1]:16.2f}")
    print("+3V2_GPS (0.4 mm), U1 pins 7/8 to local ground per A on +5V_DISP")
    print("  gap mm  grid um   Cm fF    M pH    1 MHz uV/A    10 MHz uV/A")
    for row, c, l in sections(heights, er, 0.4):
        print(f"{row} {supply(c, l, 1e6)*1e6:13.2f} {supply(c, l, 10e6)*1e6:14.2f}")


if __name__ == "__main__":
    main()
