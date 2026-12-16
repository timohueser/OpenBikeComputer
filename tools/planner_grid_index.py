"""Compose the planner release document from the small grid indexes."""

import argparse
import hashlib
import json
from pathlib import Path
import re

from . import planner_grid as grid, planner_runtime as runtime, step_request

MAP_KINDS = {"basemap", "places", "overlays", "terrain", *runtime.RELIEF, *runtime.DATA_LAYERS}
GRID = {"format": 3, "zoom": grid.ZOOM}
# The folders of the route catalog cell files, of `specs/route-catalog.md`, "Files".
ACTIVITIES = ("hiking", "bicycle", "mtb")
# The options of the release, which `release.json` repeats: a check that composes a release again reads them from it.
RELEASE_OPTIONS = ("region", "name", "bounds", "areas", "attribution", "landcover_attribution")
PACK_FORMATS = {
    "trailview-features": 6, "trailview-ground": 3, "trailview-canopy": 1,
    **{f"trailview-colour-q{quarter}": 2 for quarter in range(1, 5)},
    "snow": 1, "snow-levels": 1, "snow-seasons": 1,
}


def check_pack_format(kind, metadata):
    if kind in runtime.RELIEF and metadata.get("relief_format") != 1:
        raise ValueError("Unsupported relief format")
    if kind in PACK_FORMATS:
        key = runtime.DATA_LAYERS[kind]
        version = metadata.get(key)
        if type(version) is not int or version != PACK_FORMATS[kind]:
            raise ValueError(f"Unsupported {kind} {key}: {version!r} (expected {PACK_FORMATS[kind]})")


def compose(indexes, options):
    required = {"basemap", "places", "overlays", "terrain", "routing", "routing-cells", "pois", "addresses", "assets",
                "model", "fonts"}
    if not required <= indexes.keys():
        raise ValueError("Missing mandatory grid index")
    files = {}
    for index in indexes.values():
        if index["format"] != 1:
            raise ValueError("Unsupported grid index")
        for name, entry in index["files"].items():
            runtime.relative_path(name)
            for item in (entry, entry["transport"]):
                if (type(item["bytes"]) is not int or item["bytes"] < 0
                        or not re.fullmatch(r"[a-f0-9]{64}", item["sha256"])):
                    raise ValueError("Invalid grid file identity")
            if entry["transport"]["encoding"] not in {"identity", "gzip"}:
                raise ValueError("Unsupported grid file encoding")
            if name in files and files[name] != entry:
                raise ValueError("Conflicting grid files")
            files[name] = entry
    data = indexes["routing-cells"]["metadata"]
    if data["bounds"] != options["bounds"] or data["region"] != options["region"]:
        raise ValueError("Routing region or coverage differs")
    osm = data["source_sha256"][0]
    # The identity of the route package: specs/route-package.md.
    package = files["routing/directory.bin"]["sha256"]
    cells = {}
    expected = dict(grid.reach(options["bounds"], options["areas"]))
    for component in ("pois", "addresses"):
        index = indexes[component]
        item = index["metadata"]
        if (item["schema"] != 7 or not item["time_zone"] or item["bounds"] != options["bounds"]
                or item["osm_sha256"] != osm or item["component"] != component):
            raise ValueError("Search component, source or coverage differs")
        if item["time_zone"] != indexes["pois"]["metadata"]["time_zone"]:
            raise ValueError("Search time zone differs")
        # The search server opens the database of the release's region.
        if f"search/{component}/{options['region']}.sqlite" not in index["files"]:
            raise ValueError(f"Missing search database of {component}")
        component_cells = {cell["id"]: cell for cell in index["cells"]}
        if set(component_cells) != set(expected):
            raise ValueError("Search cell coverage differs")
        for name, bounds in expected.items():
            cell = component_cells[name]
            if cell["bounds"] != bounds:
                raise ValueError("Search cell bounds differ")
            target = cells.setdefault(name, {"id": name, "bounds": bounds, "files": []})
            target["files"].extend(cell["files"])
    for cell in cells.values():
        cell["files"].extend(f"routes/tiles/{activity}/{cell['id']}.json" for activity in ACTIVITIES)
    for kind in MAP_KINDS & indexes.keys():
        index = indexes[kind]
        info = index["metadata"]
        if kind != "terrain" and info["bounds"] != options["bounds"]:
            raise ValueError("Map coverage differs")
        check_pack_format(kind, info)
        if kind in runtime.RELIEF and (info["minzoom"] != 10 or info["maxzoom"] != 12
                                       or info["attribution"] != indexes["terrain"]["metadata"]["attribution"]):
            raise ValueError("Display relief coverage or credit differs")
        if kind in runtime.DATA_LAYERS and runtime.DATA_LAYERS[kind] not in info:
            raise ValueError("Incomplete optional map metadata")
        if kind == "places" and info["osm_sha256"] != osm:
            raise ValueError("Places use another OSM snapshot")
        if kind == "overlays" and info["routing_package"] != package:
            raise ValueError("Overlay tiles use another routing package")
    terrain = indexes["terrain"]
    identities = json.loads(terrain["metadata"]["source_sha256"])
    if not set(data["source_sha256"][1:]) <= set(identities):
        raise ValueError("Routing and maps use different terrain sources")
    for name in (name for cell in cells.values() for name in cell["files"]):
        if name not in files:
            raise ValueError(f"Missing grid file {name}")
    release = {"format": 1, **options, "osm_sha256": osm,
        "routing_package": package, "profiles": data["profiles"],
        "terrain_bounds": terrain["metadata"]["bounds"], "terrain_attribution": terrain["metadata"]["attribution"]}
    return files, release, list(cells.values())


def described(data, index):
    """The entry of a step index in `indexes` of the release document."""
    return {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest(),
            "folders": sorted({name.split("/")[0] for name in index["files"]})}


def document(release, indexes):
    """The release document, format 2: the header and the step `indexes`, which list every file. `files`,
    the files that no step index lists, stays empty."""
    return {**release, "format": 2, "grid": GRID, "indexes": indexes, "files": {}}


def read(layers):
    """The grid index of each step of `layers` by its kind, and its entry in `indexes` by its step."""
    indexes, named = {}, {}
    for name, selected in sorted(layers.items()):
        path, = selected.values()
        data = Path(path).read_bytes()
        index = json.loads(data)
        if index["kind"] in indexes:
            raise ValueError("Duplicate grid index")
        indexes[index["kind"]], named[name] = index, described(data, index)
    return indexes, named


def step(request):
    indexes, named = read(request["layers"])
    files, release, _ = compose(indexes, request["options"])
    output = Path(request["output"])
    (output / "release.json").write_bytes(runtime.encoded(document(release, named)))
    for name, data in runtime.public_metadata(files).items():
        path = output / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    step_request.metrics(request, {"files": len(files), "indexes": len(named)})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--step", action="store_true", required=True)
    parser.parse_args()
    step(step_request.read())


if __name__ == "__main__":
    main()
