"""Partition a planner map into immutable PMTiles grid archives."""

from collections import OrderedDict
from contextlib import closing, contextmanager
from itertools import islice
import argparse
import hashlib
import json
import os
import shutil
from pathlib import Path
import sqlite3
import struct
import tempfile

from . import planner_offline as offline, planner_runtime as runtime, step_pool, step_request
from .planner_geo import tile_bounds
from .planner_map_archive import lossless

# The largest pack file: specs/planner-offline.md#grid-publication-and-selection gives the reason.
PACK_BYTES = 15 * 1024 * 1024
# The size above which a pack of each base level splits: an offline area takes the low-zoom packs over it whole.
SPLIT_BYTES = {0: 2 * 1024 * 1024, 7: 2 * 1024 * 1024, 9: PACK_BYTES}
# Only TrailView reads terrain of this zoom: its own archives keep it out of the planner and the offline areas.
FINE_ZOOM = 13


def recoded(tiles):
    """Terrain tiles encoded again by libwebp: the same pixels in fewer bytes than `planner-dem` writes. Pillow holds
    the GIL while it encodes, so the tiles go to processes."""
    workers = step_pool.worker_count()
    with step_pool.pool(workers) as pool:
        while batch := list(islice(tiles, 4 * workers)):
            yield from zip((zxy for zxy, _ in batch), pool.map(smaller, (data for _, data in batch)))


def smaller(data):
    return lossless(data)[0]


def staged(path):
    """The (tile ID, bytes) records of a staging file, in tile-ID order: the tiles of a pack come in any order."""
    with path.open("rb") as records:
        index = []
        while record := records.read(12):
            tile_id, length = struct.unpack("<QI", record)
            index.append((tile_id, records.tell(), length))
            records.seek(length, 1)
        for tile_id, offset, length in sorted(index):
            records.seek(offset)
            data = records.read(length)
            if len(data) != length: raise ValueError("Incomplete tile staging file")
            yield tile_id, data


def stage(stream, tile_id, data):
    stream.write(struct.pack("<QI", tile_id, len(data)))
    stream.write(data)


def split(path):
    """Moves the tiles deeper than the zoom of the pack staged at `path` into the staging files of its four
    squares one zoom deeper, and keeps its one tile at its own zoom, if it has one, at `path`."""
    from pmtiles.tile import tileid_to_zxy

    level = int(path.name.split("-")[0])
    own, children = None, {}
    try:
        for count, (tile_id, data) in enumerate(staged(path), 1):
            z, x, y = tileid_to_zxy(tile_id)
            if z == level:
                own = tile_id, data
                continue
            child = path.with_name(f"{level + 1}-{x >> (z - level - 1)}-{y >> (z - level - 1)}")
            if child not in children: children[child] = child.open("ab")
            stage(children[child], tile_id, data)
    finally:
        for stream in children.values(): stream.close()
    if count == 1: raise ValueError(f"The pack {path.name} holds one tile of more than {PACK_BYTES} bytes")
    path.unlink()
    if own:
        with path.open("ab") as stream: stage(stream, *own)
        return [path, *children]
    return list(children)


@contextmanager
def archive(path, mbtiles):
    """The header, the metadata and the tiles ((z, x, y), bytes) of the PMTiles archive at `path`, or of the MBTiles
    database: its tiles in the order it stores them, its header and metadata as `pmtiles.convert` makes them."""
    from pmtiles.convert import mbtiles_to_header_json
    from pmtiles.reader import MmapSource, Reader, all_tiles

    if mbtiles:
        with closing(sqlite3.connect(f"{path.resolve().as_uri()}?mode=ro", uri=True)) as db:
            header, metadata = mbtiles_to_header_json(dict(db.execute("SELECT name, value FROM metadata")))
            rows = db.execute("SELECT zoom_level, tile_column, tile_row, tile_data FROM tiles")
            yield header, metadata, (((z, x, (1 << z) - 1 - row), data) for z, x, row, data in rows)
    else:
        with path.open("rb") as file:
            read = MmapSource(file)
            reader = Reader(read)
            yield reader.header(), reader.metadata(), all_tiles(read)


def pack_metadata(kind, metadata):
    """The metadata of every pack of `kind`: only what a reader of one pack decodes its tiles with."""
    keys = [runtime.DATA_LAYERS[kind]] if kind in runtime.DATA_LAYERS else []
    if kind == "snow-seasons": keys.append("seasons")
    return {key: metadata[key] for key in keys}


def map_tiles(tiles, header, metadata, target, terrain):
    """Writes `tiles` ((z, x, y), bytes), in any order, into packs in `target`: a pack holds the tiles of one square
    from its zoom down to the end of the level range of its base level. A pack file of more than the `SPLIT_BYTES` of
    its base level splits into its one tile at its own zoom and the packs of its four squares one zoom deeper. Each
    pack has `metadata`, the tile type and compression of `header`, and the bounds of its own square, so its bytes
    follow from its tiles alone. Returns the lowest and the deepest zoom of the tiles, None without a tile."""
    from pmtiles.tile import zxy_to_tileid
    from pmtiles.writer import Writer

    zooms = None
    target.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".tiles-") as temporary:
        cache = OrderedDict()
        try:
            for (z, x, y), data in recoded(tiles) if terrain else tiles:
                zooms = (min(zooms[0], z), max(zooms[1], z)) if zooms else (z, z)
                level = runtime.base_level(z)
                name = f"{level}-{x >> (z-level)}-{y >> (z-level)}"
                if terrain and z >= FINE_ZOOM: name = f"{FINE_ZOOM}/{name}"
                stream = cache.pop(name, None)
                if stream is None:
                    (Path(temporary) / name).parent.mkdir(exist_ok=True)
                    stream = (Path(temporary) / name).open("ab")
                stage(stream, zxy_to_tileid(z, x, y), data)
                cache[name] = stream
                if len(cache) > 16: cache.popitem(last=False)[1].close()
        finally:
            for stream in cache.values(): stream.close()
        pending = [path for path in Path(temporary).rglob("*") if path.is_file()]
        while pending:
            path = pending.pop()
            pack = target / f"{path.relative_to(temporary)}.pmtiles"
            pack.parent.mkdir(exist_ok=True)
            z, x, y = map(int, path.name.split("-"))
            west, south, east, north = (round(degrees * 1e7) for degrees in tile_bounds(z, x, y))
            with pack.open("wb") as destination:
                writer = Writer(destination)
                try:
                    for tile_id, data in staged(path): writer.write_tile(tile_id, data)
                    writer.finalize({"tile_type": header["tile_type"], "tile_compression": header["tile_compression"],
                                     "min_lon_e7": west, "min_lat_e7": south, "max_lon_e7": east, "max_lat_e7": north},
                                    metadata)
                finally:
                    writer.tile_f.close()
            size = pack.stat().st_size
            # A pack of one tile cannot split, so only the largest pack file stops it.
            if size > PACK_BYTES or size > SPLIT_BYTES[runtime.base_level(z)] and writer.addressed_tiles > 1:
                pack.unlink()
                pending += split(path)
            else:
                path.unlink()
    return zooms


def include_pack(files, objects, path, entry, layer, prefix=""):
    if path in files: raise ValueError(f"Two {Path(path).parts[2]} parts own {path}")
    files[path] = entry
    sha = entry["transport"]["sha256"]
    target = objects / sha
    if target.exists(): return
    source = Path(layer[f"{prefix}objects/{sha}"]).resolve(strict=True)
    try: os.link(source, target)
    except OSError: shutil.copyfile(source, target)


def join_relief(request, kind):
    output = Path(request["output"])
    objects = output / "objects"
    objects.mkdir()
    files = {}
    terrain = request["layers"]["planner/terrain/grid"]
    credit = json.loads(Path(terrain["index.json"]).read_bytes())["metadata"]["attribution"]
    for name, layer in sorted(request["layers"].items()):
        if name == "planner/terrain/grid": continue
        for path, entry in json.loads(Path(layer[f"{kind}/index.json"]).read_bytes()).items():
            include_pack(files, objects, path, entry, layer, kind + "/")
    metadata = {"tilejson": "3.0.0", "bounds": request["options"]["bounds"], "minzoom": 10, "maxzoom": 12,
                "attribution": credit, "relief_format": 1}
    if kind == "contours":
        metadata["vector_layers"] = [{"id": "contours", "fields": {"ele": "Number"}}]
    with tempfile.TemporaryDirectory() as work:
        tilejson = Path(work) / f"{kind}.json"
        tilejson.write_bytes(runtime.encoded(metadata))
        files[f"maps/{kind}.json"] = offline.pack_file(tilejson, objects)
    index = {"format": 1, "kind": kind, "files": files, "metadata": metadata}
    (output / "index.json").write_bytes(runtime.encoded(index))
    step_request.metrics(request, {"archives": len(files) - 1})


def join_terrain(request):
    """Join only this plan's packs. No previous release or tile decoder participates."""
    output = Path(request["output"])
    objects = output / "objects"
    objects.mkdir()
    files, sources, credits = {}, {}, {}
    zooms, metadata, heights = [], None, None
    for name, layer in sorted(request["layers"].items()):
        index = json.loads(Path(layer["index.json"]).read_bytes())
        sources[name] = index["source"]
        info = index["metadata"]
        if name == "planner/terrain/packs/overview":
            metadata, heights = info, index["source_sha256"]
        credits.update(dict.fromkeys(json.loads(info["terrain_credits"])))
        for path, entry in index["files"].items():
            if path == "maps/terrain.json": continue
            include_pack(files, objects, path, entry, layer)
        if len(index["files"]) > 1:
            zooms.extend((info["minzoom"], info["maxzoom"]))
    # The overview read the complete set of height inputs, including routing's reach.
    if metadata is None: raise ValueError("Missing terrain overview")
    metadata.pop("terrain_credits")
    metadata = {**metadata, "bounds": request["options"]["bounds"], "attribution": "; ".join(credits),
                "minzoom": min(zooms, default=0), "maxzoom": max(zooms, default=12)}
    if any(path.startswith("maps/tiles/terrain/13/") for path in files):
        metadata.update(maxzoom=FINE_ZOOM - 1, trailview_maxzoom=FINE_ZOOM)
    with tempfile.TemporaryDirectory() as work:
        tilejson = Path(work) / "terrain.json"
        tilejson.write_bytes(runtime.encoded(metadata))
        files["maps/terrain.json"] = offline.pack_file(tilejson, objects)
    index = {"format": 1, "kind": "terrain", "files": files, "source": sources, "metadata": metadata,
             "source_sha256": heights}
    (output / "index.json").write_bytes(runtime.encoded(index))
    step_request.metrics(request, {"archives": len(files) - 1})


def step(request):
    if request["options"].get("join"):
        return join_terrain(request)
    kind = request["options"]["kind"]
    if kind in runtime.RELIEF: return join_relief(request, kind)
    output = Path(request["output"])
    # A step that writes more than one archive names itself; its grid selects one archive.
    layer = request["layers"][request["options"].get("step", f"planner/{kind}")]
    if len(layer) != 1:
        raise ValueError("A map grid reads one archive")
    name, source = next(iter(layer.items()))
    # The packs go beside the output, which links them.
    with tempfile.TemporaryDirectory() as directory, tempfile.TemporaryDirectory(dir=output.parent) as packs:
        work = Path(directory)
        tiles = Path(packs) / kind
        with archive(Path(source), name.endswith(".mbtiles")) as (header, metadata, read):
            # Sea-only terrain has no tile: it has TileJSON and no pack.
            zooms = map_tiles(read, header, pack_metadata(kind, metadata), tiles, kind == "terrain")
        objects = output / "objects"
        files = {f"maps/tiles/{kind}/{path.relative_to(tiles).as_posix()}": offline.pack_file(path, objects)
                 for path in sorted(tiles.rglob("*.pmtiles"))}
        minzoom, maxzoom = zooms or (header["min_zoom"], header["max_zoom"])
        metadata = {**metadata, "tilejson": "3.0.0", "minzoom": minzoom, "maxzoom": maxzoom,
                    "bounds": request["options"]["bounds"]}
        if any(name.startswith(f"maps/tiles/terrain/{FINE_ZOOM}/") for name in files):
            # The tile service and an offline area stop at zoom 12; TrailView reads the zoom 13 packs.
            metadata.update(maxzoom=FINE_ZOOM - 1, trailview_maxzoom=FINE_ZOOM)
        if kind == "overlays":
            cells = json.loads(Path(request["layers"]["planner/routing/cells/grid"]["index.json"]).read_bytes())
            if metadata.get("routing_package") != cells["files"]["routing/directory.bin"]["sha256"]:
                raise ValueError("Overlay tiles use another routing package")
        index = {"format": 1, "kind": kind, "files": files, "source": offline.item(Path(source)), "metadata": metadata}
        if kind == "terrain":
            # Every client loads the TileJSON, so it names the height inputs by one digest; the index keeps their list.
            index["source_sha256"] = json.loads(metadata["source_sha256"])
            metadata["source_sha256"] = hashlib.sha256(runtime.encoded(index["source_sha256"])).hexdigest()
        tilejson = work / f"{kind}.json"
        tilejson.write_bytes(runtime.encoded(metadata))
        files[f"maps/{kind}.json"] = offline.pack_file(tilejson, objects)
        (output / "index.json").write_bytes(runtime.encoded(index))
        step_request.metrics(request, {"archives": len(files) - 1})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--step", action="store_true", required=True)
    parser.parse_args()
    step(step_request.read())


if __name__ == "__main__":
    main()
