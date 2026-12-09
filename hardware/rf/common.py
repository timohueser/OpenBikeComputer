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
from openEMS import openEMS
from openEMS.physical_constants import C0, EPS0

Z0 = 50.0


def new_model(f_lo, f_hi, max_steps=200_000, end_db=-40):
    """A solver for the band f_lo..f_hi (Hz) inside an absorbing box, and its empty structure.
    The pulse is wider than the band: a short pulse costs fewer steps."""
    fdtd = openEMS(NrTS=max_steps, EndCriteria=10 ** (end_db / 10))
    fdtd.SetGaussExcite((f_lo + f_hi) / 2, 0.6 * (f_lo + f_hi) / 2)
    fdtd.SetBoundaryCond(["PML_8"] * 6)
    csx = ContinuousStructure()
    fdtd.SetCSX(csx)
    csx.GetGrid().SetDeltaUnit(1e-3)
    return fdtd, csx


def lossy(csx, name, eps_r, tan_d, f_ref):
    """A dielectric whose loss is right at f_ref (Hz)."""
    return csx.AddMaterial(name, epsilon=eps_r, kappa=2 * np.pi * f_ref * EPS0 * eps_r * tan_d)


def mesh(fdtd, csx, f_lo, f_hi, antenna_metal, fine, fine_lines, hull_lines, mid=2.0):
    """Three grid densities. Across the antenna, cells up to `fine` in x and y: `fine_lines`
    bound that area, and each antenna edge sits a third into its cell, which is where the solver
    sees a sheet edge. The z lines there are exactly `fine_lines[2]`. Across the rest of the
    model (`hull_lines`), cells up to `mid`. In the free space around it, cells up to a 15th of
    the shortest wave. The free space is a quarter of the longest wave deep; the absorbing layer
    of 8 cells comes on top, because inside the near field it would load the antenna."""
    grid = csx.GetGrid()
    coarse = C0 / f_hi / 1e-3 / 15
    air = C0 / f_lo / 1e-3 / 4 + 8 * coarse
    fdtd.AddEdges2Grid(dirs="xy", properties=antenna_metal, metal_edge_res=fine)
    for i, axis in enumerate("xyz"):
        grid.AddLine(axis, list(fine_lines[i]))
        if axis != "z":
            # Lines closer than a third of a cell would only shorten the time step: merge them.
            merged = []
            for line in np.sort(grid.GetLines(axis)):
                if merged and line - merged[-1] < fine / 3:
                    merged[-1] = (merged[-1] + line) / 2
                else:
                    merged.append(line)
            grid.SetLines(axis, merged)
            grid.SmoothMeshLines(axis, fine, 1.3)
        lines = grid.GetLines(axis)
        grid.AddLine(axis, [h for h in hull_lines[i] if np.abs(lines - h).min() >= fine])
        grid.SmoothMeshLines(axis, mid, 1.3)
        lines = grid.GetLines(axis)
        grid.AddLine(axis, [lines[0] - air, lines[-1] + air])
        grid.SmoothMeshLines(axis, coarse, 1.3)
    return grid


def run(fdtd, port, freqs, threads=4, far_freqs=None):
    """Run the model. Returns the reflection and the impedance at the feed, what the run cost,
    and for `far_freqs` the share of the power accepted at the feed that is radiated."""
    sim_dir = tempfile.mkdtemp(prefix="obc-rf-")
    grid = fdtd.GetCSX().GetGrid()
    far_field = fdtd.CreateNF2FFBox() if far_freqs is not None else None
    here = os.getcwd()  # the solver changes the working directory
    start = time.time()
    try:
        fdtd.Run(sim_dir, cleanup=True, numThreads=threads, verbose=1)
        seconds = time.time() - start
        port.CalcPort(sim_dir, freqs)
        result = {
            "freq_hz": freqs,
            "z_in": port.uf_tot / port.if_tot,
            "s11": port.uf_ref / port.uf_inc,
            "seconds": seconds,
            "cells": int(np.prod([len(grid.GetLines(a)) for a in "xyz"])),
        }
        if far_field is not None:
            port.CalcPort(sim_dir, far_freqs)
            accepted = 0.5 * np.real(port.uf_tot * np.conj(port.if_tot))
            sphere = far_field.CalcNF2FF(sim_dir, far_freqs, np.arange(0, 181, 10), np.arange(0, 361, 10))
            result["far_freq_hz"] = far_freqs
            result["efficiency"] = np.array(sphere.Prad) / accepted
    finally:
        os.chdir(here)
        shutil.rmtree(sim_dir, ignore_errors=True)
    result["peak_mb"] = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 1024
    return result


def db(s):
    return 20 * np.log10(np.abs(s))


def dip(freqs, curve_db):
    """Frequency and depth of the deepest point."""
    i = int(np.argmin(curve_db))
    return float(freqs[i]), float(curve_db[i])


def band(freqs, curve_db, level=-10.0):
    """Edges of the band around the deepest point where the curve is below `level`."""
    i = int(np.argmin(curve_db))
    if curve_db[i] > level:
        return None
    lo = hi = i
    while lo > 0 and curve_db[lo - 1] < level:
        lo -= 1
    while hi < len(freqs) - 1 and curve_db[hi + 1] < level:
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
    ax.axhline(-10, color="#bbbbbb", lw=0.8)
    ax.set_xlim(f[0] / 1e9, f[-1] / 1e9)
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


def save_json(path, data):
    def plain(v):
        if isinstance(v, np.ndarray):
            return [plain(x) for x in v.tolist()]
        if isinstance(v, complex):
            return [v.real, v.imag]
        if isinstance(v, dict):
            return {k: plain(x) for k, x in v.items()}
        if isinstance(v, (list, tuple)):
            return [plain(x) for x in v]
        return v
    with open(path, "w") as f:
        json.dump({k: plain(v) for k, v in data.items()}, f, indent=1)
