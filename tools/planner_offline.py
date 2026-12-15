"""Publish immutable planner objects and materialize runtime files from the object pool."""

import gzip
import os
from pathlib import Path
import shutil
import tempfile

from . import planner_runtime as runtime


COMPRESSED = {".pmtiles", ".webp", ".png"}
CHUNK = 1024 * 1024


def verify(path, item):
    if path.stat().st_size != item["bytes"] or runtime.digest(path) != item["sha256"]:
        raise ValueError(f"Checksum mismatch: {path.name}")


def item(path):
    return {"bytes": path.stat().st_size, "sha256": runtime.digest(path)}


def pack_file(source, objects, compress=True):
    """Publish one immutable object. Compression runs only during publication, and not with `compress` false:
    a file that a client reads at its name (`plain` of planner_runtime) is stored as it is."""
    original = item(source)
    objects.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".pack-", dir=objects.parent) as temporary:
        compressed = Path(temporary) / "object"
        if compress and source.suffix not in COMPRESSED:
            with source.open("rb") as reader, compressed.open("wb") as target:
                with gzip.GzipFile(filename="", fileobj=target, mode="wb", compresslevel=6, mtime=0) as encoder:
                    shutil.copyfileobj(reader, encoder, CHUNK)
        if compressed.exists() and compressed.stat().st_size < original["bytes"]:
            transport = {**item(compressed), "encoding": "gzip"}
            target = objects / transport["sha256"]
            if not target.exists(): compressed.rename(target)
        else:
            transport = {**original, "encoding": "identity"}
            target = objects / original["sha256"]
            if not target.exists():
                try: os.link(source, target)
                except OSError: shutil.copyfile(source, target)
        verify(target, transport)
        with target.open("rb") as stream: os.fsync(stream.fileno())
    return {**original, "transport": transport}


def write_index(output, index):
    """Write the index of a grid step and, below `named/`, the files that a client finds by name: the block
    indexes of its grid cell files, and each plain file, which is its object."""
    (output / "index.json").write_bytes(runtime.encoded(index))
    (output / "named").mkdir()
    place = lambda name: (output / "named" / name).parent.mkdir(parents=True, exist_ok=True) or output / "named" / name
    for name, data in runtime.block_indexes(index["files"]).items():
        place(name).write_bytes(data)
    for name, entry in index["files"].items():
        if not runtime.plain(name): continue
        if entry["transport"]["encoding"] != "identity":
            raise ValueError(f"The plain file {name} is not stored as it is")
        os.link(output / "objects" / entry["sha256"], place(name))


def materialize(source, destination, document, prefixes):
    """Install the runtime files under `prefixes` from the object pool of a verified grid release."""
    for name, entry in document["files"].items():
        if not name.startswith(prefixes): continue
        path = destination / name
        if path.exists():
            verify(path, entry)
            continue
        path.parent.mkdir(parents=True, exist_ok=True)
        transport = entry["transport"]
        original = source / "objects" / transport["sha256"]
        verify(original, transport)
        temporary = path.with_suffix(path.suffix + ".partial")
        try:
            if transport["encoding"] == "identity":
                try: os.link(original, temporary)
                except OSError: shutil.copyfile(original, temporary)
            elif transport["encoding"] == "gzip":
                with gzip.open(original, "rb") as reader, temporary.open("wb") as writer:
                    remaining = entry["bytes"]
                    while chunk := reader.read(min(CHUNK, remaining + 1)):
                        remaining -= len(chunk)
                        if remaining < 0: raise ValueError("Decoded object exceeds the release size")
                        writer.write(chunk)
            else:
                raise ValueError("Unsupported object encoding")
            verify(temporary, entry)
            temporary.replace(path)
        finally:
            temporary.unlink(missing_ok=True)
