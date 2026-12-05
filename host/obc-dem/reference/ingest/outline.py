"""The outline of a model: the `geofabrik-poly` polygons of its areas, and the pixels it holds.

A service can answer heights for ground that its agency did not survey: IGN's WMS answers over
Spain with heights a hundred metres off. So a model with an outline holds no pixel outside it. The
polygons reach past a border by under 100 m to over 2 km, each country by its own margin, so two
neighbours' outlines overlap along it, by up to about 6 km in the Alps. In the overlap a pixel
belongs to the country whose outline it lies deeper in, and a tie goes to the better-ranked
country. Where one polygon reaches much farther than the other, that line lies inside the
neighbour: up to about 1 km inside Spain in the Pyrenees. The country of a model is the first part
of its key: `de-by` is of `de`.
"""

import math
from functools import lru_cache
from pathlib import Path

import numpy as np
from rasterio.features import rasterize

from .lattice import DEGREE, GRID_ORIGIN, METRES_PER_DEGREE, STEP, TILE_PX, tile_window

# How far from a pixel an edge of an outline is looked for. Two neighbours' outlines overlap by up
# to about 6 km, so a pixel in the overlap has an edge of each within this.
REACH_M = 20_000.0
# Points per pass of the distance to the edges, which holds points x edges floats.
CHUNK = 4096


@lru_cache(maxsize=64)
def read_poly(path: str) -> tuple[tuple[np.ndarray, bool], ...]:
    """The rings of an Osmosis polygon file: each a closed (lon, lat) array, and whether it is a hole."""

    lines = iter(Path(path).read_text(encoding="utf-8").splitlines()[1:])
    rings = []
    for name in lines:
        if name.strip() == "END":
            break
        points = []
        for line in lines:
            if line.strip() == "END":
                break
            points.append([float(value) for value in line.split()[:2]])
        ring = np.array(points, dtype="float64")
        rings.append((np.vstack([ring, ring[:1]]), name.strip().startswith("!")))
    return tuple(rings)


def inside(path: str, ti: int, tj: int):
    """The pixels of tile `ti`, `tj` whose centre lies in the polygon of `path`."""

    rings = read_poly(path)
    # Holes last, so that they cut every ring they lie in.
    shapes = [({"type": "Polygon", "coordinates": [ring.tolist()]}, 0 if hole else 1)
              for ring, hole in sorted(rings, key=lambda ring: ring[1])]
    return rasterize(shapes, out_shape=(TILE_PX, TILE_PX), transform=tile_window(ti, tj).transform,
                     fill=0, dtype="uint8").astype(bool)


def depth(path: str, lon, lat):
    """Metres from each point to the nearest edge of the polygon of `path`, at most `REACH_M`."""

    scale = math.cos(math.radians(float(np.mean(lat))))
    reach = REACH_M / METRES_PER_DEGREE
    x, y = lon * scale, lat
    edges = []
    for ring, _ in read_poly(path):
        a, b = ring[:-1], ring[1:]
        near = ((np.maximum(a[:, 0], b[:, 0]) * scale >= x.min() - reach)
                & (np.minimum(a[:, 0], b[:, 0]) * scale <= x.max() + reach)
                & (np.maximum(a[:, 1], b[:, 1]) >= y.min() - reach)
                & (np.minimum(a[:, 1], b[:, 1]) <= y.max() + reach))
        edges.append(np.hstack([a[near] * [scale, 1], b[near] * [scale, 1]]))
    edges = np.vstack(edges)
    nearest = np.full(x.shape, reach)
    if len(edges):
        ax, ay, dx, dy = edges[:, 0], edges[:, 1], edges[:, 2] - edges[:, 0], edges[:, 3] - edges[:, 1]
        length = np.maximum(dx * dx + dy * dy, 1e-18)
        for start in range(0, x.size, CHUNK):
            px, py = x[start:start + CHUNK, None], y[start:start + CHUNK, None]
            t = np.clip(((px - ax) * dx + (py - ay) * dy) / length, 0.0, 1.0)
            gap = np.hypot(ax + t * dx - px, ay + t * dy - py).min(axis=1)
            nearest[start:start + CHUNK] = np.minimum(gap, reach)
    return nearest * METRES_PER_DEGREE


def shares(outlines: dict[str, list[str]], keys, ti: int, tj: int) -> dict:
    """For each model of `keys`, best first, two masks of tile `ti`, `tj`: the pixels of its country,
    which it holds before the models of other countries, and the pixels of its outline, outside which
    it holds none. A model without an outline has every pixel in both."""

    everywhere = np.ones((TILE_PX, TILE_PX), bool)
    result = {key: (everywhere, everywhere) for key in keys}
    countries = {}
    for key in keys:
        countries.setdefault(key.split("-")[0], set()).update(outlines.get(key, ()))
    names = [name for name in countries if countries[name]]  # in the order of `keys`: best first
    if not names:
        return result
    masks = {path: inside(path, ti, tj) for name in names for path in countries[name]}
    held = np.array([np.any([masks[path] for path in countries[name]], axis=0) for name in names])
    owner = np.argmax(held, axis=0)
    shared = held.sum(axis=0) > 1
    if shared.any():
        rows, cols = np.nonzero(shared)
        lat = (GRID_ORIGIN + ((ti + 1) * TILE_PX - 1 - rows) * STEP + STEP // 2) / DEGREE
        lon = (GRID_ORIGIN + (tj * TILE_PX + cols) * STEP + STEP // 2) / DEGREE
        deepest = np.full(rows.size, -1.0)
        for k, name in enumerate(names):
            for path in sorted(countries[name]):
                metres = np.where(masks[path][rows, cols], depth(path, lon, lat), -1.0)
                deeper = metres > deepest
                owner[rows[deeper], cols[deeper]] = k
                deepest[deeper] = metres[deeper]
    for key in keys:
        if outlines.get(key):
            within = np.any([masks[path] for path in outlines[key]], axis=0)
            result[key] = (within & (owner == names.index(key.split("-")[0])), within)
    return result
