"""Capture Scalgo/Syke land-cover windows on the native 2 m Finnish grid."""

import math

import numpy as np
import rasterio
from rasterio.io import MemoryFile
from rasterio.transform import from_origin
from rasterio.warp import transform_bounds
from rasterio.windows import Window

from . import sources

# The EPSG:3067 grid edges in Maanpeite2022Scalgo's DescribeCoverage.
ENVELOPE = (61684, 6605838, 732908, 7776452)
PIXEL = 2
# An Int16 band of 2048 × 2048 uses 8 MiB uncompressed.
WINDOW_PIXELS = 2048


def grid(bounds, extent):
    west, south = map(max, zip(bounds[:2], extent[:2]))
    east, north = map(min, zip(bounds[2:], extent[2:]))
    if west >= east or south >= north:
        return None
    w, s, e, n = transform_bounds("EPSG:4326", "EPSG:3067", west, south, east, north)
    w, s = max(ENVELOPE[0], PIXEL * math.floor(w / PIXEL)), max(ENVELOPE[1], PIXEL * math.floor(s / PIXEL))
    e, n = min(ENVELOPE[2], PIXEL * math.ceil(e / PIXEL)), min(ENVELOPE[3], PIXEL * math.ceil(n / PIXEL))
    return (w, s, e, n) if w < e and s < n else None


def native_window(url, coverage, box):
    left, bottom, right, top = box
    shape = ((top - bottom) // PIXEL, (right - left) // PIXEL)
    transform = from_origin(left, top, PIXEL, PIXEL)
    params = [("service", "WCS"), ("version", "2.0.1"), ("request", "GetCoverage"),
              ("coverageId", coverage), ("subset", f"E({left},{right})"), ("subset", f"N({bottom},{top})"),
              ("format", "image/tiff"), ("geotiff:compression", "Deflate")]

    def check(body):
        with MemoryFile(body) as mem, mem.open() as src:
            if (src.driver != "GTiff" or src.crs != "EPSG:3067" or src.count != 1 or src.dtypes != ("int16",)
                    or src.transform != transform or src.shape != shape):
                raise ValueError(f"{coverage}: unexpected WCS grid at {left},{bottom}")
            src.read(1)  # A truncated TIFF can still have a valid header.

    return sources.get(url, params=params, check=check)


def fetch_windows(source, entry, bounds, out):
    box = grid(bounds, source["extent"])
    target = out / "landcover.tif"
    if box is None or target.exists():
        return
    w, s, e, n = box
    width, height = (e - w) // PIXEL, (n - s) // PIXEL
    selected = [int(value) for value, _ in entry["legend"]["classes"]]
    part = target.with_suffix(".tif.part")
    with rasterio.open(part, "w", driver="GTiff", width=width, height=height, count=1, dtype="uint16",
                       crs="EPSG:3067", transform=from_origin(w, n, PIXEL, PIXEL), nodata=0,
                       tiled=True, compress="deflate", sparse_ok=True, BIGTIFF="IF_SAFER") as dst:
        for row in range(0, height, WINDOW_PIXELS):
            for col in range(0, width, WINDOW_PIXELS):
                window = Window(col, row, min(width - col, WINDOW_PIXELS), min(height - row, WINDOW_PIXELS))
                cache = out / f".window-{row}-{col}.tif"
                if not cache.exists():
                    box = tuple(map(int, dst.window_bounds(window)))
                    sources.write(cache, native_window(source["fetch"]["url"], entry["layer"], box))
                with rasterio.open(cache) as src:
                    values = src.read(1)
                keep = np.isin(values, selected)
                if keep.any():
                    dst.write(np.where(keep, values, 0).astype("uint16"), 1, window=window)
    part.replace(target)
    for cache in out.glob(".window-*.tif"):
        cache.unlink()
