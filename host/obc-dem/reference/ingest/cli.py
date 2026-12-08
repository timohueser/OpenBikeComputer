"""The steps of `obc data source prepare terrain`: a country's border, one block of 4 x 4 archive tiles,
and the index.

The archive is one format: pooled bare-earth height on the OBCT lattice at 2^6 µdeg, in tiles of
2^16 µdeg: the maximum in `int16` metres, and the mean in `int32` decimetres. A prepared version
packs them into one GeoTIFF per 2^18 µdeg block and pool.
Every country branch is an adapter in `ingest/sources/`. The baker knows the tiles only, and
`specs/obct-terrain.md` §10 is the tile contract both sides read.

A source adapter has one job: give the shared tail rasters that cover the box, in any CRS
and any dtype. The tail pools them onto the lattice by the contract's rule — a lattice
pixel keeps the maximum of the source pixels whose centres lie in it — so a rock tower one
source pixel wide survives the 7 m step.
"""

import argparse
import fcntl
import json
import os
import re
import shutil
import signal
import sys
import threading
import time
import urllib.error
from pathlib import Path

import numpy as np

from .archive import (MEAN, coarse, local_rasters, padded, pixel_digest, pool_tile, priority_rank, samples,
                      write_raster)
from .lattice import (BLOCK_PX, BLOCK_TILES, MEAN_NODATA, NODATA, TILE_PX, Refuse, block_path, block_window,
                      check_world, covering_window, in_block, tile_bounds, tile_window)
from . import border
from .outline import held
from .sources import SOURCES, ManualSource
from .sources.base import registry


# The exit code of a block that a provider refused with a 403 or a 429: `REFUSED` of tools/refusal.py, so
# that `obc data` starts no more blocks.
REFUSED = 75


# How GDAL names the HTTP status of a failed read: `GDAL` of tools/refusal.py.
GDAL = re.compile(r"HTTP response code(?: on \S+)?: (\d{3})\b")


def refused(error) -> bool:
    """Whether `error`, or an error that it came from, is a 403 or a 429 answer."""
    while error is not None:
        if isinstance(error, urllib.error.HTTPError):
            if error.code in (403, 429):
                return True
        elif (status := GDAL.search(str(error))) and int(status[1]) in (403, 429):
            return True
        error = error.__cause__ or error.__context__
    return False


def registered(key: str):
    if key not in SOURCES:
        raise Refuse(f"unknown source `{key}`; this tool implements {', '.join(sorted(SOURCES))}")
    return SOURCES[key]


def command_fetch(args) -> int:
    """One block of a version of `terrain`, for `obc data source prepare`: each tile `<ti>-<tj>=<keys>`
    of `--block`, its models (keys joined by commas) pooled onto the lattice and folded, so that the
    best model with a height holds each pixel. A model whose row has `areas` needs the polygon file of
    each as `--outline <key>=<polygon file>`, and its country's border as `--border <country>=<file>`
    (`outline.held`). It writes `18/<bi>/<bj>.tif`, the maximum, and `mean/18/<bi>/<bj>.tif`, the
    mean; then `<bi>-<bj>.tiles`, the sources of each tile with a height, best first, its bias samples
    (`samples`) and the files its models lack (`missing`); then `<bi>-<bj>.mean.sha256` and
    `<bi>-<bj>.sha256`, the digests of their pixels. Where no model has a height in the block it writes only the empty `<bi>-<bj>.none`.

    The raw rasters of a tile go to `--work` and go when the tile is pooled; `--work` is removed at
    the end whatever happens, so disk holds only the rasters of the tiles that run and the store
    never sees them. `--shared` is what the blocks of one prepare share: the summit check of each
    model, and a file that a whole region is published in.
    """

    def stop(*_):
        # `uv run` forwards the SIGTERM that its process group also gets: a second one must not
        # cut short the `finally` that removes the raw rasters.
        signal.signal(signal.SIGTERM, signal.SIG_IGN)
        sys.exit(143)

    signal.signal(signal.SIGTERM, stop)
    stop_with_parent()
    bi, bj = parse_tile(args.block, "--block")
    work, out = Path(args.work), Path(args.out)
    shared = Path(args.shared) if args.shared else work / "shared"
    tiles = {}
    for text in args.tiles:
        tile, _, keys = text.partition("=")
        ti, tj = parse_tile(tile, "a tile")
        if (ti // BLOCK_TILES, tj // BLOCK_TILES) != (bi, bj) or not keys:
            raise Refuse(f"{text} is not <ti>-<tj>=<keys> of a tile of block {args.block}")
        check_world(tile_bounds(ti, tj), text)
        tiles[ti, tj] = keys.split(",")
    outlines = {}
    for text in args.outline:
        key, _, path = text.partition("=")
        if not key or not path:
            raise Refuse(f"--outline {text} is not <key>=<polygon file>")
        outlines.setdefault(key, []).append(path)
    borders = {}
    for text in args.border:
        country, _, path = text.partition("=")
        if not country or not path:
            raise Refuse(f"--border {text} is not <country>=<border file>")
        borders[country] = path
    bounded = {key for keys in tiles.values() for key in keys if key in SOURCES and registry(key).get("areas")}
    unbounded = sorted(key for key in bounded if key not in outlines or key.split("-")[0] not in borders)
    if unbounded:
        raise Refuse(f"{', '.join(unbounded)}: a model with `areas` holds only their polygons in its country; "
                     "give each polygon file as --outline <key>=<file> and its country's border as "
                     "--border <country>=<file>")
    blocks = {MEAN: np.full((BLOCK_PX, BLOCK_PX), MEAN_NODATA, "int32"),
              "": np.full((BLOCK_PX, BLOCK_PX), NODATA, "int16")}
    made = {}
    try:
        for (ti, tj), keys in sorted(tiles.items()):
            into = in_block(ti, tj)
            source = np.full((TILE_PX, TILE_PX), -1, "int8")
            missing = []
            ranked = sorted(set(keys), key=priority_rank)
            held_by = held(outlines, borders, ranked, ti, tj)
            for rank, key in enumerate(ranked):
                model = registered(key)
                pooled = pool_model(model, ti, tj, work / f"{ti:04}-{tj:04}" / key, shared)
                missing += [f"{model.key} {name}" for name in model.missing]
                if pooled is None:
                    continue
                taken = (pooled[0] != NODATA) & held_by[key] & (source < 0)
                source[taken] = rank
                for root, tile in (("", pooled[0]), (MEAN, pooled[1])):
                    blocks[root][into][taken] = tile[taken]
            if (source >= 0).any() or missing:
                made[f"{ti:04}/{tj:04}"] = {"sources": [key for k, key in enumerate(ranked) if (source == k).any()],
                                            "samples": samples(blocks[MEAN][into]),
                                            **({"missing": sorted(missing)} if missing else {})}
        out.mkdir(parents=True, exist_ok=True)
        name = f"{bi:04}-{bj:04}"
        if not made:
            (out / f"{name}.none").touch()
            return 0
        (out / f"{name}.tiles").write_text(json.dumps(made, sort_keys=True), encoding="utf-8")
        for root, mark in ((MEAN, "mean.sha256"), ("", "sha256")):
            written, path = block_path(work / "pooled" / root, bi, bj), block_path(out / root, bi, bj)
            write_raster(written, block_window(bi, bj), blocks[root])
            path.parent.mkdir(parents=True, exist_ok=True)
            os.replace(written, path)
            # Last, and the maximum last of all: a digest names a whole block.
            (out / f"{name}.{mark}").write_text(pixel_digest(blocks[root]), encoding="utf-8")
    finally:
        shutil.rmtree(work, ignore_errors=True)
    return 0


def pool_model(source, ti: int, tj: int, work: Path, shared: Path):
    """The maximum and the mean of `source` in tile `ti`, `tj`, or `None` where it has no height."""

    source.shared = shared
    check_summit(source, shared)
    source.missing = []
    box = tile_bounds(ti, tj)
    if coarse(source, ti, tj):
        box = padded(box, source)
    try:
        return pool_tile(rasters(source, box, work), source, ti, tj)
    finally:
        shutil.rmtree(work, ignore_errors=True)


# How far the highest pooled height near a row's summit may stand from the surveyed one. The geoid
# stands 20 m to 60 m above the ellipsoid over Europe and its islands, so an ellipsoidal or wrongly
# referenced model misses by more; a 5 m model reads a sharp summit a few metres low.
SUMMIT_TOLERANCE_M = 10.0
# The half side of the box read around a summit, in degrees: about 1 km of latitude. Each summit
# of a row is the highest point within it, so a coordinate a few hundred metres off still finds it.
SUMMIT_BOX = 0.01


def check_summit(source, shared: Path) -> None:
    """Refuse a model whose heights miss its row's `summit`, before any of its heights are used.

    One prepare checks a model once: the tile that checks first writes `checks/<key>.ok` in
    `shared`, under a lock, and the others read it.
    """

    if source.summit is None:
        return
    checks = shared / "checks"
    checks.mkdir(parents=True, exist_ok=True)
    passed = checks / f"{source.key}.ok"
    with (checks / f"{source.key}.lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        if passed.exists():
            return
        name, lon, lat, metres = source.summit
        box = (lon - SUMMIT_BOX, lat - SUMMIT_BOX, lon + SUMMIT_BOX, lat + SUMMIT_BOX)
        near = covering_window(box)
        work = checks / source.key
        heights = []
        try:
            found = rasters(source, box, work)
            # A hole at the summit would read as a wrong datum, or pass on the ground beside it.
            if source.missing:
                raise Refuse(f"{source.key}: {name} cannot be checked, the server does not give {source.missing[0]}")
            for ti in range(near.row0 // TILE_PX, (near.row0 + near.rows - 1) // TILE_PX + 1):
                for tj in range(near.col0 // TILE_PX, (near.col0 + near.cols - 1) // TILE_PX + 1):
                    pooled = pool_tile(found, source, ti, tj)
                    if pooled is None:
                        continue
                    tile, top = tile_window(ti, tj), (ti + 1) * TILE_PX
                    rows = slice(max(0, top - near.row0 - near.rows), max(0, top - near.row0))
                    cols = slice(max(0, near.col0 - tile.col0), max(0, near.col0 + near.cols - tile.col0))
                    part = pooled[0][rows, cols]
                    heights.extend(part[part != NODATA].tolist())
        finally:
            shutil.rmtree(work, ignore_errors=True)
        if not heights:
            raise Refuse(f"{source.key}: the model has no height within {SUMMIT_BOX}° of {name} ({lat}, "
                         f"{lon}); the row's summit or its extent is wrong")
        highest = max(heights)
        if abs(highest - metres) > SUMMIT_TOLERANCE_M:
            raise Refuse(f"{source.key}: {name} is {metres} m, and the highest height of the model within "
                         f"{SUMMIT_BOX}° of it is {highest} m; its heights are not the orthometric metres "
                         f"of `{source.vertical_datum}`")
        passed.touch()


def rasters(source, box, work: Path):
    """The rasters of `source` that cover `box`, fetched or read from the delivery."""

    if isinstance(source, ManualSource):
        # A delivery is like a credential: the environment names its directory and the datum
        # that the owner read in the order's metadata.
        prefix = f"OBC_REFERENCE_{source.key.upper().replace('-', '_')}"
        base = Path(os.environ.get(f"{prefix}_INPUT", "").strip())
        # `obc data` runs the fetch in the repository root, not where the variable was set.
        if base.name and not base.is_absolute():
            raise Refuse(f"{prefix}_INPUT is `{base}`: give the absolute path of the delivery")
        if not base.name or not base.is_dir():
            raise Refuse(f"{source.key} is ordered by hand: set {prefix}_INPUT to the directory of the delivery")
        # A portal that publishes orthometric and ellipsoidal products side by side cannot say which
        # an order held, and the two stand tens of metres apart, which is the size of a lift.
        if source.confirm_datum and os.environ.get(f"{prefix}_DATUM", "").strip() != source.confirm_datum:
            raise Refuse(f"{source.key} delivers more than one vertical datum: read the order's metadata and set "
                         f"{prefix}_DATUM={source.confirm_datum} when it says so; nothing here converts an "
                         "ellipsoidal height")
        return local_rasters(source, base, box, work)
    source.require_credential()
    # Outside its `extent` the product has no data, so only the overlap is downloaded.
    west, south, east, north = source.extent
    box = (max(box[0], west), max(box[1], south), min(box[2], east), min(box[3], north))
    return source.fetch(box, work) if box[0] < box[2] and box[1] < box[3] else []


def command_border(args) -> int:
    """The border of `--country` in its extracts, as a polygon file at `--out`, whole or not at all."""

    name, rings = border.build(args.country, args.extract)
    out = Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    part = out.with_name(out.name + ".part")
    border.write(part, name, rings)
    os.replace(part, out)
    return 0


def command_index_terrain(args) -> int:
    """`index.json` of a version of `terrain`: the index of the version before (`--base`), where the
    tiles of `--keys` (tile id to its sources, best first) replace the tiles of the blocks of
    `--blocks` (block ids), the blocks that this version made. The models of `--models` were
    fetched on `--fetched`. `--missing` (tile id to the files its models lack) replaces the same
    tiles of the ledger `missing`, which is left out when empty. A model keeps the `glo30_bias_m` of
    the version before, else takes the
    one of `--biases` (model to metres)."""

    base = json.loads(Path(args.base).read_text(encoding="utf-8")) if args.base else {}
    keys = json.loads(Path(args.keys).read_text(encoding="utf-8"))
    remade = set(json.loads(Path(args.blocks).read_text(encoding="utf-8")))

    def block(tile):
        ti, tj = (int(part) for part in tile.split("/"))
        return f"{ti // BLOCK_TILES:04}/{tj // BLOCK_TILES:04}"

    contributors = {tile: held for tile, held in base.get("contributors", {}).items() if block(tile) not in remade}
    contributors.update(keys)
    missing = {tile: files for tile, files in base.get("missing", {}).items() if block(tile) not in remade}
    missing.update(json.loads(Path(args.missing).read_text(encoding="utf-8")))
    sources = dict(base.get("sources", {}))
    for key in filter(None, args.models.split(",")):
        source = registered(key)
        bias = {"glo30_bias_m": sources[key]["glo30_bias_m"]} if "glo30_bias_m" in sources.get(key, {}) else {}
        sources[key] = {"product": source.product, "attribution": source.credit(args.fetched),
                        "licence": source.licence, "vertical_datum": source.vertical_datum, "fetched": args.fetched,
                        **bias}
    for key, metres in json.loads(Path(args.biases).read_text(encoding="utf-8")).items():
        sources[key] = {**sources[key], "glo30_bias_m": metres}
    used = {key for held in contributors.values() for key in held}
    index = {"block_log2": 18, "step_log2": 6, "tile_log2": 16, "contributors": contributors,
             "sources": {key: facts for key, facts in sources.items() if key in used},
             **({"missing": missing} if missing else {})}
    Path(args.out).write_text(json.dumps(index, sort_keys=True, separators=(",", ":"), ensure_ascii=False),
                              encoding="utf-8")
    return 0


def stop_with_parent() -> None:
    """Stop this process when the process `OBC_PARENT_PID` names ends, so an orphan never removes
    the work directory of a later run."""

    parent = int(os.environ.get("OBC_PARENT_PID") or 0)

    def watch():
        while True:
            time.sleep(2)
            try:
                os.kill(parent, 0)
            except ProcessLookupError:
                os.kill(os.getpid(), signal.SIGTERM)
                return

    if parent:
        threading.Thread(target=watch, daemon=True).start()


def parse_tile(text: str, what: str) -> tuple[int, int]:
    i, _, j = text.partition("-")
    if not (len(i) == len(j) == 4 and i.isdigit() and j.isdigit()):
        raise Refuse(f"{what} {text} is <i>-<j>, two four-digit indices")
    return int(i), int(j)


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)

    fetch = commands.add_parser("fetch", help="one block of a version of terrain into --out, for obc data")
    fetch.add_argument("tiles", nargs="+", help=f"<ti>-<tj>=<keys>: a tile and its source keys joined by commas, "
                                                f"of {', '.join(sorted(SOURCES))}")
    fetch.add_argument("--block", required=True, help="<bi>-<bj>, the block of 4 x 4 archive tiles")
    fetch.add_argument("--work", required=True, help="where the raw rasters go; removed at the end")
    fetch.add_argument("--out", required=True, help="where the pooled block goes")
    fetch.add_argument("--shared", help="what the blocks of one prepare share; default: inside --work")
    fetch.add_argument("--outline", action="append", default=[], metavar="KEY=POLY",
                       help="a polygon file of the areas of a model, once per area")
    fetch.add_argument("--border", action="append", default=[], metavar="COUNTRY=POLY",
                       help="the border of the country of a model with areas, from `border`")
    fetch.set_defaults(run=command_fetch)

    edge = commands.add_parser("border", help="a country's OSM border as a polygon file, for obc data")
    edge.add_argument("--country", required=True, help="the ISO 3166-1 alpha-2 code, such as FR")
    edge.add_argument("--extract", action="append", required=True, help="an OSM extract that holds the border")
    edge.add_argument("--out", required=True, help="the polygon file to write")
    edge.set_defaults(run=command_border)

    tiles = commands.add_parser("index-terrain", help="index.json of a version of terrain, for obc data")
    tiles.add_argument("--base", help="index.json of the version before")
    tiles.add_argument("--keys", required=True, help="a JSON object of tile id to its sources, best first")
    tiles.add_argument("--blocks", required=True, help="a JSON list of the ids of the blocks that the version made")
    tiles.add_argument("--models", required=True, help="the source keys that this version fetched")
    tiles.add_argument("--missing", required=True, help="a JSON object of tile id to the files its models lack")
    tiles.add_argument("--biases", required=True, help="a JSON object of source key to its GLO-30 bias in metres")
    tiles.add_argument("--fetched", required=True, help="the day of the data, YYYY-MM-DD")
    tiles.add_argument("--out", required=True, help="the index.json to write")
    tiles.set_defaults(run=command_index_terrain)

    args = parser.parse_args(argv)
    try:
        return args.run(args)
    except Refuse as refusal:
        print(f"ingest: {refusal}", file=sys.stderr)
        return REFUSED if refused(refusal) else 1

