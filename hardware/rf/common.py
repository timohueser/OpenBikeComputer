"""Shared pieces of the antenna models: run one model, read its tuning curve and its cost.

All lengths are millimetres. The tuning curve is the reflection at the feed in dB against
50 ohm: 0 dB reflects everything, -10 dB lets 90 % of the power into the antenna.
"""

import json
import os
import resource
import shutil
import tempfile
import time

import numpy as np
from CSXCAD import ContinuousStructure
from CSXCAD.CSProperties import CSPropLumpedElement, CSPropMetal
from openEMS import openEMS
from openEMS.physical_constants import C0, EPS0, Z0 as FREE_SPACE

Z0 = 50.0
# Directions in which the far field is taken, degrees.
THETA, PHI = np.arange(0, 181, 10), np.arange(0, 360, 10)


def new_model(f_lo, f_hi):
    """A solver for the band f_lo..f_hi (Hz) inside an absorbing box, and its empty structure.
    The pulse is wider than the band: a short pulse costs fewer steps. A run ends when the
    energy has fallen by 40 dB, or by OBC_RF_END_DB: a body that rings outside the band can hold
    a run long after the band's figures have settled."""
    end_db = float(os.environ.get("OBC_RF_END_DB", 40))
    fdtd = openEMS(NrTS=200_000, EndCriteria=10 ** (-end_db / 10))
    fdtd.SetGaussExcite((f_lo + f_hi) / 2, 0.6 * (f_lo + f_hi) / 2)
    fdtd.SetBoundaryCond(["PML_8"] * 6)
    csx = ContinuousStructure()
    fdtd.SetCSX(csx)
    csx.GetGrid().SetDeltaUnit(1e-3)
    return fdtd, csx


def lossy(csx, name, eps_r, tan_d, f_ref):
    """A dielectric whose loss is right at f_ref (Hz)."""
    return csx.AddMaterial(name, epsilon=eps_r, kappa=2 * np.pi * f_ref * EPS0 * eps_r * tan_d)


def sheet(material, shape, z, priority=10):
    """A flat polygon of `material` at height z."""
    material.AddPolygon(np.array(shape).T, "z", z, priority=priority)


def slab(material, shape, z0, z1, priority=10):
    """A polygon of `material` from height z0 to z1."""
    material.AddLinPoly(np.array(shape).T, "z", z0, z1 - z0, priority=priority)


def edge_lines(shape, fine):
    """Grid lines (xs, ys) for a copper polygon: a third of a cell inside and two thirds outside
    each edge that runs along an axis and is longer than a cell."""
    edges = list(zip(shape, shape[1:] + shape[:1]))
    turn = np.sign(sum(x0 * y1 - x1 * y0 for (x0, y0), (x1, y1) in edges))
    xs, ys = [], []
    for (x0, y0), (x1, y1) in edges:
        # The copper lies left of an edge of a polygon that turns left.
        if abs(x1 - x0) < 1e-6 and abs(y1 - y0) > fine:
            inside = -turn * np.sign(y1 - y0)
            xs += [x0 + inside * fine / 3, x0 - inside * 2 * fine / 3]
        elif abs(y1 - y0) < 1e-6 and abs(x1 - x0) > fine:
            inside = turn * np.sign(x1 - x0)
            ys += [y0 + inside * fine / 3, y0 - inside * 2 * fine / 3]
    return xs, ys


def mesh(fdtd, csx, f_lo, f_hi, antenna_metal, fine, fine_lines, hull_lines, mid=2.0):
    """Three grid densities. Across the antenna, cells up to `fine` in x and y: `fine_lines`
    bound that area, and each antenna edge sits a third into its cell, which is where the solver
    sees a sheet edge. The solver finds the edges of the boxes of `antenna_metal`; a model of
    polygons passes None and the lines of `edge_lines` in `fine_lines`. The z lines there are
    exactly `fine_lines[2]`. Across the rest of the model (`hull_lines`), cells up to `mid`. In
    the free space around it, cells up to a 15th of the shortest wave. The free space is a
    quarter of the longest wave deep; the absorbing layer of 8 cells comes on top, because
    inside the near field it would load the antenna."""
    grid = csx.GetGrid()
    coarse = C0 / f_hi / 1e-3 / 15
    air = C0 / f_lo / 1e-3 / 4 + 8 * coarse
    if antenna_metal is not None:
        fdtd.AddEdges2Grid(dirs="xy", properties=antenna_metal, metal_edge_res=fine)
    for i, axis in enumerate("xyz"):
        grid.AddLine(axis, list(fine_lines[i]))
        if axis != "z":
            # Lines a third of a cell apart or closer would only shorten the time step: merge
            # them. `nudge` keeps rounding from deciding a gap of exactly a third or a whole cell.
            nudge = 1.001
            merged = []
            for line in np.sort(grid.GetLines(axis)):
                if merged and line - merged[-1] < fine / 3 * nudge:
                    merged[-1] = (merged[-1] + line) / 2
                else:
                    merged.append(line)
            grid.SetLines(axis, merged)
            grid.SmoothMeshLines(axis, fine * nudge, 1.3)
        for h in sorted(hull_lines[i]):
            if np.abs(grid.GetLines(axis) - h).min() >= fine:
                grid.AddLine(axis, float(h))
        grid.SmoothMeshLines(axis, mid, 1.3)
        lines = grid.GetLines(axis)
        grid.AddLine(axis, [lines[0] - air, lines[-1] + air])
        grid.SmoothMeshLines(axis, coarse, 1.3)
    # The solver leaves out a sheet or a wire that lies between grid lines, and the merging and
    # smoothing above move lines: each flat side of a box of metal or of a lumped part, and each
    # polygon of metal, goes onto the nearest line.
    lines = [np.array(grid.GetLines(axis)) for axis in "xyz"]
    nearest = lambda axis, at: float(lines[axis][np.abs(lines[axis] - at).argmin()])
    for prop in csx.GetAllProperties():
        if isinstance(prop, (CSPropMetal, CSPropLumpedElement)):
            for prim in prop.GetAllPrimitives():
                if prim.GetTypeName() == "Box":
                    start, stop = list(prim.GetStart()), list(prim.GetStop())
                    for axis in (a for a in range(3) if start[a] == stop[a]):
                        start[axis] = stop[axis] = nearest(axis, start[axis])
                    prim.SetStart(start)
                    prim.SetStop(stop)
                elif prim.GetTypeName() == "Polygon":
                    prim.SetElevation(nearest(prim.GetNormDir(), prim.GetElevation()))
    return grid


def run(build, count, freqs, driven=None, radiated_hz=None):
    """Runs the model once per driven port (all `count`, or the first `driven`): `build(active)`
    returns the solver with that port driven, and all its ports. Returns the scattering matrix
    s[frequency, to, from] against 50 ohm and what the runs cost.

    With `radiated_hz` (frequencies out of `freqs`) also `radiated[frequency, port, port]`: for
    waves `a` sent into the ports, `a.conj() @ radiated @ a` is the power that leaves the model
    as radiation, in the unit in which `abs(a) ** 2` is the power sent in. A model with one port
    radiates the share `radiated[:, 0, 0]` of the power sent in. And `far[port, frequency, part,
    THETA, PHI]`: the far field r·E of a unit wave sent into each driven port, in its theta and
    phi parts, which tells where the radiation goes."""
    s = np.zeros((len(freqs), count, count), complex)
    fields = []
    threads = int(os.environ.get("OBC_RF_CPUS", 4))
    here = os.getcwd()  # the solver changes the working directory
    start = time.time()
    for active in range(driven or count):
        fdtd, ports = build(active)
        box = fdtd.CreateNF2FFBox(frequency=list(radiated_hz)) if radiated_hz is not None else None
        sim_dir = tempfile.mkdtemp(prefix="obc-rf-")
        try:
            fdtd.Run(sim_dir, cleanup=True, numThreads=threads, verbose=1)
            for port in ports:
                port.CalcPort(sim_dir, freqs, ref_impedance=Z0)
            for i, port in enumerate(ports):
                s[:, i, active] = port.uf_ref / ports[active].uf_inc
            if box is not None:
                far = box.CalcNF2FF(sim_dir, list(radiated_hz), THETA, PHI)
                sent = ports[active].uf_inc[np.abs(freqs[:, None] - radiated_hz).argmin(axis=0)]
                fields.append(far.r * np.stack([far.E_theta, far.E_phi], axis=1) / sent[:, None, None, None])
        finally:
            os.chdir(here)
            shutil.rmtree(sim_dir, ignore_errors=True)
    grid = fdtd.GetCSX().GetGrid()
    radiated = {}
    if fields:
        # Power per solid angle, summed over the sphere.
        weight = np.sin(np.radians(THETA)) * np.radians(THETA[1]) * np.radians(PHI[1])
        fields = np.array(fields)
        radiated = {"radiated_hz": np.array(radiated_hz),
                    "radiated": Z0 / FREE_SPACE * np.einsum("kfctp,lfctp,t->fkl", fields.conj(), fields, weight),
                    "far": fields}
    return {
        "freq_hz": freqs,
        "s": s,
        **radiated,
        "seconds": time.time() - start,
        "end_db": float(os.environ.get("OBC_RF_END_DB", 40)),
        "cells": int(np.prod([len(grid.GetLines(a)) for a in "xyz"])),
        "peak_mb": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 1024,
    }


def db(s):
    return 20 * np.log10(np.abs(s))


def dip(freqs, curve_db):
    """Frequency and depth of the deepest point."""
    i = int(np.argmin(curve_db))
    return float(freqs[i]), float(curve_db[i])


def band(freqs, curve_db):
    """Edges of the band around the deepest point where the curve is below -10 dB."""
    i = int(np.argmin(curve_db))
    if curve_db[i] > -10:
        return None
    lo = hi = i
    while lo > 0 and curve_db[lo - 1] < -10:
        lo -= 1
    while hi < len(freqs) - 1 and curve_db[hi + 1] < -10:
        hi += 1
    return float(freqs[lo]), float(freqs[hi])


def plot(path, title, simulated, published, marks=()):
    """Simulated tuning curves over the published ones. Both map a label to (Hz, dB) arrays;
    `marks` are (lo, hi, label) bands."""
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt

    fig, ax = plt.subplots(figsize=(8, 4.5), dpi=130)
    for lo, hi, label in marks:
        ax.axvspan(lo / 1e9, hi / 1e9, color="#d9e8f5", lw=0)
        ax.text((lo + hi) / 2e9, 0.3, label, ha="center", va="bottom", fontsize=8, color="#4a6a8a")
    for (label, (f, v)), style in zip(published.items(), ["-", "--", ":"]):
        ax.plot(np.asarray(f) / 1e9, v, style, color="#8a8a8a", lw=1.6, label=label)
    low = 0.0
    for (label, (f, v)), color in zip(simulated.items(), ["#c0392b", "#1f6fb2"]):
        ax.plot(np.asarray(f) / 1e9, v, color=color, lw=2.2, label=label)
        low = min(low, np.min(v))
        ax.set_xlim(f[0] / 1e9, f[-1] / 1e9)
    ax.axhline(-10, color="#bbbbbb", lw=0.8)
    ax.set_ylim(min(-30, np.floor(low / 5) * 5), 2)
    ax.set_xlabel("frequency, GHz")
    ax.set_ylabel("reflected at the feed, dB (lower is better)")
    ax.set_title(title, fontsize=11)
    ax.legend(fontsize=8, loc="lower right")
    fig.tight_layout()
    fig.savefig(path)
    plt.close(fig)


def report(result):
    if "dip" in result:
        f, depth = result["dip"]
        line = f"dip {f / 1e6:.0f} MHz at {depth:.1f} dB"
        if result.get("band_10db"):
            lo, hi = result["band_10db"]
            line += f", below -10 dB from {lo / 1e6:.0f} to {hi / 1e6:.0f} MHz"
        print(line)
    print(f"cost: {result['seconds']:.0f} s, {result['peak_mb']:.0f} MB peak, {result['cells'] / 1e3:.0f} k cells")


def load_json(path):
    """A result as `save_json` wrote it."""
    with open(path) as f:
        data = json.load(f)
    for key in ("freq_hz", "s", "radiated_hz", "radiated", "far"):
        if key in data:
            data[key] = np.array(data[key])
    for key in ("s", "radiated", "far"):
        if key in data:
            data[key] = data[key][..., 0] + 1j * data[key][..., 1]
    return data


def save_json(path, data):
    def plain(v):
        if isinstance(v, np.ndarray):
            return [plain(x) for x in v.tolist()]
        if isinstance(v, complex):
            return [v.real, v.imag]
        if isinstance(v, (list, tuple)):
            return [plain(x) for x in v]
        return v
    with open(path, "w") as f:
        json.dump({k: plain(v) for k, v in data.items()}, f, indent=1)
