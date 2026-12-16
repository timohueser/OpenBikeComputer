"""Metre isolines for the display grid. Keep the two-pixel buffer through the contact check."""

from collections import defaultdict
import gzip

import contourpy
import numpy as np
import shapely

from . import planner_mvt as mvt

EXTENT = 8192
STEP = {10: 200, 11: 100, 12: 20}
# The map stretches source zoom 12 to every closer zoom, so it keeps finer detail.
TOLERANCE = {10: 5, 11: 5, 12: 1}


def levels(low, high, zoom):
    step = STEP[zoom]
    return range(int(np.ceil(low / step)) * step, int(np.floor(high)) + 1, step)


def doubled(grid):
    """Catmull-Rom midpoints along the first axis, clamped between their neighbours. Drops the outer samples."""
    a, b, c, d = grid[:-3], grid[1:-2], grid[2:-1], grid[3:]
    result = np.empty((2 * len(grid) - 5, *grid.shape[1:]), grid.dtype)
    result[::2] = grid[1:-1]
    middle = (9 * (b + c) - a - d) / 16
    # Next to missing data the midpoint is linear, so lines reach as far as the samples do.
    middle = np.where(np.isnan(middle), (b + c) / 2, middle)
    result[1::2] = np.clip(middle, np.minimum(b, c), np.maximum(b, c))
    return result


def simplify(points, tolerance):
    """Pin every vertex in the shared strip, including the first segment on either side of the seam."""
    edge = ((points <= 16) | (points >= EXTENT - 16)).any(axis=1)
    def reduce(line):
        return shapely.simplify(shapely.LineString(line), tolerance, preserve_topology=False).coords[:]

    if not edge.any(): return reduce(points)
    result = []
    for part in np.split(points, np.flatnonzero(edge[1:] != edge[:-1]) + 1):
        if len(part) > 2 and np.all((part[0] > 16) & (part[0] < EXTENT - 16)):
            result.extend(reduce(part))
        else:
            result.extend(part)
    return result


def contacts(lines, elevations):
    """Lines of different heights that touch, after rounding to the exact coordinates written to MVT."""
    lines = np.asarray(lines)
    left, right = shapely.STRtree(lines).query(lines)
    check = (left < right) & (elevations[left] != elevations[right])
    pairs = np.stack((left[check], right[check]))
    return np.unique(pairs[:, shapely.intersects(*lines[pairs])])


def folded(line):
    """A ring with no area left retraces itself."""
    x, y = np.asarray(line.coords).T
    return line.is_closed and not np.sum(x[:-1] * y[1:] - x[1:] * y[:-1])


def protect(paths, elevations, tolerance):
    def snapped(path):
        points = np.rint(path)
        # Rounding a nearby point onto an edge would add a crossing to just one of the neighbours.
        for edge in (0, EXTENT):
            near = (points == edge) & (path != edge)
            points[near] += np.sign(path[near] - edge)
        return shapely.remove_repeated_points(shapely.LineString(points))

    traced = [snapped(path) for path in paths]
    lines = []
    for path, full in zip(paths, traced):
        # Keep the simplified line unless it folds or touches itself where the traced one does not.
        simple = snapped(np.asarray(simplify(path, tolerance)))
        line = min(simple, full, key=lambda line: (folded(line), not line.is_simple))
        # Rounding can fold a tiny ring flat, and then it has nothing left to draw.
        lines.append(shapely.LineString() if folded(line) else line)
    restored = set()
    while len(bad := contacts(lines, elevations)):
        change = set(bad) - restored
        if not change:
            raise ContourPrecisionError(f"Contour elevations touch at full precision: {np.unique(elevations[bad])}")
        for i in change: lines[i] = shapely.LineString() if folded(traced[i]) else traced[i]
        restored.update(change)
    return lines


class ContourPrecisionError(ValueError):
    """Even the traced lines touch on the display grid."""


def contours(heights, zoom):
    """The 520² DEM includes four pixels on all sides. Average centres to a 519² corner grid, then halve its spacing."""
    grid = (heights[1:, 1:] + heights[:-1, 1:] + heights[1:, :-1] + heights[:-1, :-1]) * 0.25
    if not np.isfinite(grid).any(): return None
    fine = doubled(doubled(grid).T).T
    axis = np.arange(len(fine)) * 8 - 32
    generator = contourpy.contour_generator(x=axis, y=axis, z=fine, corner_mask=False)
    paths, elevations = [], []
    for h in levels(np.nanmin(grid), np.nanmax(grid), zoom):
        for line in generator.lines(h):
            paths.append(line)
            elevations.append(h)
    if not paths: return None
    lines = protect(paths, np.array(elevations), TOLERANCE[zoom])
    groups = defaultdict(list)
    for h, line in zip(elevations, lines):
        if line.length:
            groups[h].append(np.asarray(line.coords, dtype=int).tolist())
    if not groups: return None
    layer = mvt.Layer("contours")
    for identity, (height, parts) in enumerate(groups.items()):
        layer.add(identity, {"ele": height}, mvt.LINESTRING, mvt.line(parts))
    return gzip.compress(layer.encode(EXTENT), compresslevel=9, mtime=0)
