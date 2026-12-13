"""Join the label glyph ranges of a planner map for offline selection."""

import argparse
import gzip
from itertools import chain
import json
from pathlib import Path, PurePosixPath
import tempfile

from . import planner_mvt as mvt, planner_grid_pack as pack, planner_offline as offline, step_request

# A copy of the basemap text fields: protomaps `layers(..., {lang: "en"})` in `map-style.ts`, and
# the place names: `planner-poi-icons` in `companion-ios/ReplayAssets/prepare.mjs` and `PlaceMarks.svelte`. A style,
# `lang` or protomaps change must update it.
LABEL_KEYS ={"name", "name:en", "pgf:name", "name2", "pgf:name2", "name3", "pgf:name3",
              "ref", "ref:en", "shield_text", "addr_housenumber"}


def label_texts(tile, fields=LABEL_KEYS):
    """Yield the distinct strings of the `fields` of each layer of one vector tile."""
    for field, layer in mvt.fields(tile):
        if field != 3: continue
        keys, values, labels = [], [], set()
        for field, value in mvt.fields(layer):
            if field == 3: keys.append(value.decode())
            elif field == 4: values.append(next((text.decode() for number, text in mvt.fields(value) if number == 1), None))
            elif field == 2:
                for packed in (packed for number, packed in mvt.fields(value) if number == 2):
                    tags = mvt.packed(packed)
                    labels.update(zip(tags[::2], tags[1::2]))
        yield from {values[value] for key, value in labels if keys[key] in fields and values[value]}


def archive_texts(archives, fields=LABEL_KEYS):
    """Yield the strings of the `fields` of each tile of the vector tile `archives`."""
    from pmtiles.reader import MmapSource, all_tiles
    for archive in archives:
        with archive.open("rb") as file:
            for _, tile in all_tiles(MmapSource(file)):
                yield from label_texts(gzip.decompress(tile) if tile[:2] == b"\x1f\x8b" else tile, fields)


def map_texts(tiles):
    """Yield the label strings of the basemap and places archives of `tiles` ({name: archive}), and
    the route references of its overlay archives: `network-{cycling,hiking,mtb}-labels` in
    `route-overlays.ts` draw only the overlay `ref`."""
    archives = lambda kind: [path for name, path in sorted(tiles.items()) if name.startswith(f"maps/tiles/{kind}/")]
    yield from archive_texts(archives("basemap") + archives("places"))
    yield from archive_texts(archives("overlays"), {"ref"})


def glyph_ranges(texts):
    """Return the indices (code point // 256) of the glyph ranges that `texts` use. It keeps their characters, not the
    texts, so its memory does not grow with the labels of the map."""
    # MapLibre requests the glyphs of the drawn text: the style upper-cases some labels, and Arabic
    # letters become presentation forms U+FB50-U+FEFF. `str.upper` maps each character on its own, so the upper
    # case of each character gives the upper case of a text.
    characters = set(chain.from_iterable(texts))
    ranges = {ord(c) >> 8 for character in characters for c in character + character.upper()}
    return ranges | ({251, 252, 253, 254} if ranges & {6, 7, 8} else set())


def offline_fonts(ranges, source, names, work):
    """Join the glyph `ranges` of each font stack of `names`, files below `source`, into one file.

    MapLibre keeps only the glyphs of the requested range, so every range path of a stack can
    share this file. A missing range file stalls the labels of each tile that requests it."""
    stacks = {}
    start = lambda name: int(PurePosixPath(name).stem.split("-")[0])
    for name in names:
        path = PurePosixPath(name)
        if path.parent.parent == PurePosixPath("maps/assets/fonts") and path.suffix == ".pbf":
            stacks.setdefault(path.parent.name, []).append(name)
    result = {}
    for stack, names in sorted(stacks.items()):
        target = work / "fonts" / f"{stack}.pbf"
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(b"".join((source / name).read_bytes() for name in sorted(names, key=start)
                                    if start(name) >> 8 in ranges))
        result[target] = names
    return result


def step(request):
    with tempfile.TemporaryDirectory() as temporary:
        work = Path(temporary)
        source, tiles = work / "source", {}
        for number, files in enumerate(request["layers"].values()):
            grid = step_request.view(files, work / f"grid-{number}")
            index = json.loads((grid / "index.json").read_bytes())
            offline.materialize(grid, source, index, ("maps/assets/fonts/",))
            # `pack_file` stores a `.pmtiles` file as is, so its object is the archive.
            tiles.update({name: grid / "objects" / entry["transport"]["sha256"] for name, entry in index["files"].items()
                          if name.startswith("maps/tiles/") and name.endswith(".pmtiles")})
        ranges = glyph_ranges(map_texts(tiles))
        names = [path.relative_to(source).as_posix() for path in (source / "maps/assets/fonts").rglob("*.pbf")]
        joined = offline_fonts(ranges, source, names, work)
        files = {f"offline/fonts/{path.name}": path for path in joined}
        aliases = {name: f"offline/fonts/{path.name}" for path, names in joined.items() for name in names}
        pack.pack_index(request, "fonts", files, aliases=aliases)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--step", action="store_true", required=True)
    parser.parse_args()
    step(step_request.read())


if __name__ == "__main__":
    main()
