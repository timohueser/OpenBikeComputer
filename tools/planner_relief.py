"""Bake the two web display products from a terrain block and its neighbours."""

from contextlib import ExitStack, closing
from functools import lru_cache
import io
import math
from pathlib import Path
import sqlite3
import tempfile
import warnings

import numpy as np
from PIL import Image
from pmtiles.tile import Compression, TileType, tileid_to_zxy, zxy_to_tileid

from . import planner_grid_maps as packs, planner_offline as offline, planner_runtime as runtime, step_pool, step_request
from .planner_contours import contours, ContourPrecisionError
from .planner_map_archive import selected


def decode(data):
    with Image.open(io.BytesIO(data)) as image:
        if image.size != (512, 512): raise ValueError("Unexpected terrain dimensions")
        r, g, b, alpha = np.asarray(image.convert("RGBA"), dtype=np.float32).transpose(2, 0, 1)
    heights = (r * 65536 + g * 256 + b - 100000) / 10
    heights[alpha != 255] = np.nan
    return heights


def padded(read, z, x, y):
    """Four pixels for the Lanczos filter and one for the central difference."""
    result = np.full((522, 522), np.nan, np.float32)
    strips = [(slice(5), slice(-5, None)), (slice(5, -5), slice(None)), (slice(-5, None), slice(5))]
    for j, (rows, source_y) in enumerate(strips):
        for i, (cols, source_x) in enumerate(strips):
            tile = read(z, x + i - 1, y + j - 1)
            if tile is not None: result[rows, cols] = tile[source_y, source_x]
    return result


def shade(heights, z, y):
    metres = 40075016 / (512 * 2**z * math.cosh(math.pi * (1 - 2 * (y + 0.5) / 2**z)))
    dx = (heights[1:-1, 2:] - heights[1:-1, :-2]) * 0.5
    dy = (heights[2:, 1:-1] - heights[:-2, 1:-1]) * 0.5
    value = 118 * (dx + dy) / np.sqrt(dx*dx + dy*dy + metres*metres)
    neutral = np.rint(128 + np.clip(np.nan_to_num(value), -128, 127) * 0.5).astype("uint8")
    image = Image.fromarray(neutral).resize((390, 390), Image.Resampling.LANCZOS).crop((3, 3, 387, 387)).convert("RGB")
    known = np.isfinite(heights[5:-5, 5:-5])
    if not known.all():
        image.putalpha(Image.fromarray(known.astype("uint8") * 255).resize(image.size, Image.Resampling.NEAREST))
    output = io.BytesIO()
    image.save(output, format="WEBP", quality=48, method=3)
    return output.getvalue()


def database(path):
    return sqlite3.connect(f"{Path(path).resolve().as_uri()}?mode=ro&immutable=1", uri=True)


def render(job):
    files, keys = job
    with ExitStack() as stack:
        sources = {key: stack.enter_context(closing(database(path))) for key, path in files.items()}

        @lru_cache(maxsize=12)
        def read(z, x, y):
            db = sources.get("whole") or sources.get(f"{x >> (z-7)}-{y >> (z-7)}")
            if db is None: return None
            row = db.execute("SELECT tile_data FROM tiles WHERE zoom_level=? AND tile_column=? AND tile_row=?",
                             (z, x, (1 << z) - 1 - y)).fetchone()
            return decode(row[0]) if row else None

        result = []
        for z, x, y in keys:
            heights = padded(read, z, x, y)
            try:
                lines = contours(heights[1:-1, 1:-1], z)
            except ContourPrecisionError as error:
                warnings.warn(f"Omitting contours at {z}/{x}/{y}: {error}")
                lines = None
            result.append(((z, x, y), shade(heights, z, y), lines))
        return result


def step(request):
    options, output = request["options"], Path(request["output"])
    files = {name.split("/")[-1] if "/detail/" in name else "whole": data["terrain.mbtiles"]
             for name, data in request["layers"].items()}
    with closing(database(files[options["square"]])) as db:
        rows = db.execute("SELECT zoom_level,tile_column,tile_row FROM tiles WHERE zoom_level BETWEEN 10 AND 12 "
                          "ORDER BY zoom_level,tile_row,tile_column")
        keys = [(z, x, (1 << z) - 1 - row) for z, x, row in rows]
    keys = [key for key in keys if any(selected(key, area) for area in options["areas"])]
    # One row fragment per job shares decoded neighbours. Only two jobs per worker may wait in memory.
    jobs = [(files, keys[i:i+8]) for i in range(0, len(keys), 8)]
    workers = min(step_pool.worker_count(192 << 20), len(jobs)) or 1
    with tempfile.TemporaryDirectory(dir=output.parent) as temp:
        work = Path(temp)
        vector = work / "lines"

        def raster():
            with vector.open("wb") as stream, step_pool.pool(workers) as pool:
                for batch in pool.map(render, jobs, buffersize=2 * workers):
                    for key, image, lines in batch:
                        if lines: packs.stage(stream, zxy_to_tileid(*key), lines)
                        yield key, image

        for kind, tiles, fmt, compression in [
            ("shade", raster(), TileType.WEBP, Compression.NONE),
            ("contours", ((tileid_to_zxy(i), body) for i, body in packs.staged(vector)), TileType.MVT, Compression.GZIP),
        ]:
            target = work / kind
            packs.map_tiles(tiles, {"tile_type": fmt, "tile_compression": compression}, {"relief_format": 1}, target, False)
            dest = output / kind
            dest.mkdir()
            entries = {f"maps/tiles/{kind}/{path.name}": offline.pack_file(path, dest / "objects")
                       for path in sorted(target.glob("*.pmtiles"))}
            (dest / "index.json").write_bytes(runtime.encoded(entries))
    step_request.metrics(request, {"tiles": len(keys)})


if __name__ == "__main__":
    step(step_request.read())
