"""Which pixels a model holds: inside the `geofabrik-poly` polygons of its areas, and in its country.

A service can answer heights for ground that its agency did not survey: IGN's WMS answers over
Spain with heights a hundred metres off. So a model with an outline holds no pixel outside it. The
polygons reach past a border by under 100 m to over 2 km, so the country's OSM border
(`border.py`) decides between the models of two countries. A country claims the pixels inside its
border that the polygons of one of its models hold; a model holds a pixel that its country claims,
or that no country claims, such as in Belgium, at sea, or in Saarland, which no German model
covers. Where two claims overlap, as at Mont Blanc, the models of both hold the pixel. The country
of a model is the first part of its key: `de-by` is of `de`.
"""

from functools import lru_cache
from pathlib import Path

import numpy as np
from rasterio.enums import MergeAlg
from rasterio.features import rasterize

from .lattice import TILE_PX, tile_window


@lru_cache(maxsize=64)
def read_poly(path: str) -> tuple[np.ndarray, ...]:
    """The rings of an Osmosis polygon file, each a closed (lon, lat) array."""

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
        rings.append(np.vstack([ring, ring[:1]]))
    return tuple(rings)


def inside(path: str, ti: int, tj: int):
    """The pixels of tile `ti`, `tj` whose centre an odd number of the rings of `path` hold: a hole,
    and an island in a hole, need no mark."""

    shapes = [({"type": "Polygon", "coordinates": [ring.tolist()]}, 1) for ring in read_poly(path)]
    count = rasterize(shapes, out_shape=(TILE_PX, TILE_PX), transform=tile_window(ti, tj).transform,
                      fill=0, dtype="uint8", merge_alg=MergeAlg.add)
    return (count % 2).astype(bool)


def held(outlines: dict[str, list[str]], borders: dict[str, str], keys, ti: int, tj: int) -> dict:
    """For each model of `keys`, the pixels of tile `ti`, `tj` that it may hold. A country claims
    the pixels inside its border that the polygons of one of its models hold, so whether a pixel is
    claimed does not depend on which tiles a regional model reaches. A model without an outline may
    hold every pixel."""

    everywhere = np.ones((TILE_PX, TILE_PX), bool)
    within = {key: np.any([inside(path, ti, tj) for path in outlines[key]], axis=0)
              for key in keys if outlines.get(key)}
    reach = {}
    for key, mask in within.items():
        country = key.split("-")[0]
        reach[country] = reach.get(country, mask) | mask
    claimed = {country: inside(borders[country], ti, tj) & mask for country, mask in reach.items()}
    nowhere = ~np.any(list(claimed.values()), axis=0) if claimed else everywhere
    return {key: within[key] & (claimed[key.split("-")[0]] | nowhere) if key in within else everywhere
            for key in keys}
