"""Metre isolines for the display grid. Keep the two-pixel buffer through the contact check."""

from collections import defaultdict
import gzip

import contourpy
import numpy as np
import shapely

from . import planner_mvt as mvt


def levels(low, high, zoom):
    step = {10: 200, 11: 100, 12: 10}[zoom]
    return [h for h in range(int(np.ceil(low / step)) * step, int(np.floor(high)) + 1, step)
            if zoom != 12 or not h % 20 or not h % 50]


def simplify(points):
    """Pin every vertex in the shared strip, including the first segment on either side of the seam."""
    edge = ((points <= 16) | (points >= 8192 - 16)).any(axis=1)
    def reduce(line):
        return shapely.simplify(shapely.LineString(line), 5, preserve_topology=False).coords[:]

    if not edge.any(): return reduce(points)
    result = []
    for part in np.split(points, np.flatnonzero(edge[1:] != edge[:-1]) + 1):
        if len(part) > 2 and np.all((part[0] > 16) & (part[0] < 8192 - 16)):
            result.extend(reduce(part))
        else:
            result.extend(part)
    return result


def contacts(lines, elevations):
    """Pairs that can be visible together, after rounding to the exact coordinates written to MVT."""
    lines = np.asarray(lines)
    left, right = shapely.STRtree(lines).query(lines)
    a, b = elevations[left], elevations[right]
    together = ((a % 20 == 0) & (b % 20 == 0)) | ((a % 50 == 0) & (b % 50 == 0))
    check = (left < right) & (a != b) & together
    pairs = np.stack((left[check], right[check]))
    return np.unique(pairs[:, shapely.intersects(*lines[pairs])])


def protect(paths, elevations, fine_edges=()):
    simple = []
    for path in paths:
        # A neighbour can require finer interior precision. Only shared samples decide edge precision.
        coarse = (path == 0) | (path == 8192)
        for axis, edge in fine_edges:
            coarse[:, axis] &= path[:, axis] != edge
        seam = coarse.any(axis=1)
        path[seam] = np.rint(path[seam] / 2) * 2
        reduced = simplify(path)
        simple.append(np.asarray(reduced) if len(reduced) >= 2 else path)
    for divisor in ((1,) if fine_edges else (2, 1)):
        def snapped(path):
            points = np.rint(path / divisor)
            # Rounding a nearby point onto an edge would add a crossing to just one of the neighbours.
            for edge in (0, 8192):
                near = (points == edge // divisor) & (path != edge)
                points[near] += np.sign(path[near] - edge)
            return shapely.remove_repeated_points(shapely.LineString(points))

        lines = [snapped(path) for path in simple]
        restored = set()
        while True:
            bad = contacts(lines, elevations)
            if not len(bad):
                return 8192 // divisor, lines
            change = set(bad) - restored
            if not change: break
            for i in change: lines[i] = snapped(paths[i])
            restored.update(change)
    raise ContourPrecisionError(f"Contour elevations touch at full precision: {np.unique(elevations[bad])}")


class ContourPrecisionError(ValueError):
    """Even the original paths cannot be represented on the finest display grid."""


def contours(heights, zoom):
    """The 518² DEM includes three pixels on all sides. Average centres to a common 517² corner grid."""
    grid = (heights[1:, 1:] + heights[:-1, 1:] + heights[1:, :-1] + heights[:-1, :-1]) * 0.25
    if not np.isfinite(grid).any(): return None
    axis = np.arange(-2, 515) * 16
    generator = contourpy.contour_generator(x=axis, y=axis, z=grid, corner_mask=False)
    paths, elevations = [], []
    for h in levels(np.nanmin(grid), np.nanmax(grid), zoom):
        for line in generator.lines(h):
            paths.append(line)
            elevations.append(h)
    if not paths: return None
    # At extent 4096 there are eight units per terrain pixel. A steep edge can collapse two levels.
    edges = np.stack((grid[:, 2], grid[:, -3], grid[2], grid[-3]))
    steep = np.any(np.abs(np.diff(edges)) >= 8 * {10: 200, 11: 100, 12: 20}[zoom], axis=1)
    sides = [(0, 0), (0, 8192), (1, 0), (1, 8192)]
    extent, lines = protect(paths, np.array(elevations), [side for side, fine in zip(sides, steep) if fine])
    groups = defaultdict(list)
    for h, line in zip(elevations, lines):
        if line.length:
            groups[h].append(np.asarray(line.coords, dtype=int).tolist())
    if not groups: return None
    layer = mvt.Layer("contours")
    for identity, (height, parts) in enumerate(groups.items()):
        layer.add(identity, {"ele": height}, mvt.LINESTRING, mvt.line(parts))
    return gzip.compress(layer.encode(extent), compresslevel=9, mtime=0)
