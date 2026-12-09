"""The ground sources of the TrailView material and lithology: `ground.json` of data/trailview/, as
specs/trailview-tiles.md defines it. A source is read by the reader of its protocol, its native classes
become codes through its legend, and its combine rule joins them into the layer.

`fetch` is the capture of a source with a captured vector protocol: the
features of a service, or of a file of the archive, over a box.
"""

import collections
import contextlib
import fnmatch
import hashlib
import itertools
import json
import math
import os
import re
import subprocess
import sys
import tempfile
import time
import urllib.parse
import zipfile
from concurrent.futures import ThreadPoolExecutor
from functools import lru_cache, partial
from pathlib import Path
from typing import NamedTuple

import numpy as np

from . import colour, tiles

GROUND = Path(__file__).resolve().parents[2] / "data/trailview/ground.json"
# The readers of the steps. A capture writes vector files over a box.
PROTOCOLS = ("raster", "vector", "arcgis-features", "asig-kml", "bgt-features", "archive-features", "osm")
CAPTURED = ("arcgis-features", "asig-kml", "bgt-features", "archive-features")
VECTOR = ("vector", *CAPTURED)
MATCHES = ("code", "prefix", "word", "tags")
COMBINES = ("authority", "refine")
# A code is one byte.
CODES = 256
# Feature requests of this many ids or features.
FEATURE_BATCH = 200
# Features per page of an archive capture. Chosen, not measured: a page of a national map stays in memory.
ARCHIVE_PAGE = 5000
# The space that an unpacked copy leaves free on the disk of the store: `RESERVE` of host/obc-data/src/store.rs.
RESERVE = 4 << 30
TRIES = 6
# The share of the listed ids that may vanish before an ArcGIS capture fetches them.
VANISHED = 0.001
# Features per read of a vector file while the step keeps its units.
UNITS_CHUNK = 50_000


class Tile(NamedTuple):
    """A tile that a chain bakes: its EPSG:3857 transform and texel size in metres; for the material, the
    quarters of the satellite, the year's highest NDVI codes, the lithology, and `heights()`, the heights of
    the terrain in metres (NaN where it has none) or None without a terrain tile."""

    transform: object
    texel: float
    quarters: dict | None
    most: np.ndarray | None
    rock: np.ndarray | None
    heights: object = None


def mercator_m(lon, lat):
    """EPSG:3857 metres of degrees."""
    r = tiles.EARTH_M / (2 * math.pi)
    lat = np.clip(np.asarray(lat, float), -85.06, 85.06)
    return r * np.radians(np.asarray(lon, float)), r * np.log(np.tan(np.pi / 4 + np.radians(lat) / 2))


def spread(index, lost, otherwise, avoid=None, steps=None):
    """Lost texels take the value of the nearest texel that is neither lost nor in `avoid`, spreading
    one row or column per step; those it does not reach within `steps` take `otherwise`."""
    index = index.copy()
    source = ~lost if avoid is None else ~lost & ~avoid
    open_ = lost.copy()
    step = 0
    while open_.any() and step != steps:
        step += 1
        filled = np.zeros_like(source)
        for axis, d in ((0, 1), (0, -1), (1, 1), (1, -1)):
            near, near_source = np.zeros_like(index), np.zeros_like(source)
            to, src = (slice(1, None), slice(None, -1)) if d > 0 else (slice(None, -1), slice(1, None))
            if axis == 0:
                near[to], near_source[to] = index[src], source[src]
            else:
                near[:, to], near_source[:, to] = index[:, src], source[:, src]
            fill = open_ & near_source
            index[fill] = near[fill]
            filled |= fill
            open_ &= ~fill
        if not filled.any():
            break
        source |= filled
    index[open_] = otherwise
    return index


def box_mean(a, r):
    """The mean over a (2r + 1)² box, edges repeated."""
    n = 2 * r + 1
    s = np.pad(np.pad(a, r, mode="edge").cumsum(0).cumsum(1), ((1, 0), (1, 0)))
    return (s[n:, n:] - s[:-n, n:] - s[n:, :-n] + s[:-n, :-n]) / (n * n)


class Vocabulary:
    """The codes of `materials.json`."""

    def __init__(self, vocabulary):
        self.material = {entry["id"]: code for code, entry in enumerate(vocabulary["materials"])}
        self.lithology = {entry["id"]: code for code, entry in enumerate(vocabulary["lithologies"])}
        if len(self.material) > 64:
            raise ValueError(f"{len(self.material)} materials do not fit in the 6 bits of the material byte")
        self.water = self.material["inland-water"]

    def round_shores(self, material, px_m, texel):
        """Finer than a raster's pixels, its shores are stair-stepped: water by the majority within
        half a pixel instead, and land that loses its water takes the nearest land's material."""
        r = round(px_m / 2 / texel)
        if not r:
            return material
        material = material.copy()
        water = box_mean((material == self.water).astype(np.float32), r) > 0.5
        lost = (material == self.water) & ~water
        material[water] = self.water
        return spread(material, lost, self.material["grassland"], avoid=(material == self.material["none"]) | water)


class Legend:
    """A source's native classes as codes of its layer, 0 for none. `code` matches the whole value, or
    the last part of a URI; `prefix` the longest class that starts the value; `word` the class found
    earliest in the text, ignoring case, the longest on a tie; `tags` the first class whose tags an OSM
    area has. A `word` legend's `qualifier` names its own class where its word follows the found word
    within `within` characters, or stands in a text without a class."""

    def __init__(self, legend, codes):
        self.match = legend["match"]
        self.classes = [(native, codes[name]) for native, name in legend["classes"]]
        self.exact = {native: code for native, code in self.classes} if self.match == "code" else {}
        self.qualifier = legend.get("qualifier")
        if self.qualifier:
            self.qualifier = {**self.qualifier, "code": codes[self.qualifier["class"]]}

    def __call__(self, value):
        if value is None:
            return 0
        if self.match == "tags":
            return next((code for tags, code in self.classes if all(value.get(k) == v for k, v in tags.items())), 0)
        value = str(value)
        if self.match == "code":
            return self.exact.get(value) or self.exact.get(value.rsplit("/", 1)[-1], 0)
        if self.match == "prefix":
            found = [(len(native), code) for native, code in self.classes if value.startswith(native)]
            return max(found)[-1] if found else 0
        lower = value.lower()
        found = min(((lower.find(native), -len(native), code) for native, code in self.classes if native in lower), default=None)
        if q := self.qualifier:
            at = lower.find(q["word"])
            if at >= 0 and (found is None or 0 <= at - found[0] + found[1] <= q["within"]):
                return q["code"]
        return found[2] if found else 0

    def table(self, values=None, count=256):
        """The codes of the raster values 0 to `count` - 1, each the native class that `values` names for it."""
        return np.array([self(value if values is None else values.get(str(value))) for value in range(count)], np.uint8)

    def where(self, field):
        """An ArcGIS `where` that keeps the features whose `field` may have a class."""
        quote = lambda text: "'" + text.replace("'", "''") + "'"
        if self.match == "code":
            terms = [f"{field} = {quote(native)} OR {field} LIKE {quote('%/' + native)}" for native, _ in self.classes]
        elif self.match == "prefix":
            terms = [f"{field} LIKE {quote(native + '%')}" for native, _ in self.classes]
        else:
            words = [native for native, _ in self.classes] + ([self.qualifier["word"]] if self.qualifier else [])
            terms = [f"LOWER({field}) LIKE {quote('%' + word + '%')}" for word in words]
        return " OR ".join(terms)


def combine(out, proposed, rule, fine, keep=()):
    """The layer `out` with the codes that `proposed` gives by `rule`: `authority` takes each code but
    0 and leaves the codes `keep` as they are; `refine` takes a code where `fine[code, out]`, where it
    names the texel more precisely."""
    at = fine[proposed, out] if rule == "refine" else (proposed != 0) & ~np.isin(out, keep)
    out = out.copy()
    out[at] = proposed[at]
    return out


def refinements(refines, codes):
    """`fine[code, coarser]`: whether the code names the coarser code more precisely."""
    fine = np.zeros((CODES, CODES), bool)
    for name, coarser in refines.items():
        fine[codes[name], [codes[c] for c in coarser]] = True
    return fine


class Burn:
    """Polygons with a code, burnt onto tiles: the smaller over the larger, 0 under none. `within(box)`
    gives the geometries, codes and areas that meet an EPSG:3857 box."""

    def burn(self, transform, size=tiles.TILE):
        from rasterio.features import rasterize

        x0, y0 = transform.c, transform.f
        geometries, codes, areas = self.within((x0, y0 + transform.e * size, x0 + transform.a * size, y0))
        if not len(codes):
            return np.zeros((size, size), np.uint8)
        order = np.argsort(-np.asarray(areas), kind="stable")
        return rasterize([(geometries[i], codes[i]) for i in order], out_shape=(size, size), transform=transform, dtype=np.uint8)

    def __call__(self, tile):
        return self.burn(tile.transform)

    def near(self, tile, reach_m):
        """The codes, and where there are none, the nearest code within `reach_m`."""
        from affine import Affine

        pad = round(reach_m / tile.texel)
        t = tile.transform
        codes = self.burn(Affine(t.a, 0, t.c - pad * t.a, 0, t.e, t.f - pad * t.e), tiles.TILE + 2 * pad)
        return spread(codes, codes == 0, 0, steps=pad)[pad:pad + tiles.TILE, pad:pad + tiles.TILE]


class Polygons(Burn):
    """Polygons [(geometry in EPSG:3857, code)] in memory."""

    def __init__(self, polygons):
        import shapely

        self.geometries = [geometry for geometry, _ in polygons]
        self.codes = [code for _, code in polygons]
        self.areas = shapely.area(self.geometries) if polygons else []
        self.tree = shapely.STRtree(self.geometries)

    def within(self, box):
        import shapely

        found = self.tree.query(shapely.box(*box))
        return [self.geometries[i] for i in found], [self.codes[i] for i in found], [self.areas[i] for i in found]


class Units(Burn):
    """The units of a vector source over the bounds that its legend names, kept in the GeoPackage `path`
    in EPSG:3857 with their code and area, and read per tile: a national map never fits in memory. A
    file is a GeoPackage or a zipped Shapefile by its name, else GeoJSON, as the answer of a WFS whose
    name is its query; a store object has no extension."""

    def __init__(self, files, entry, bounds, legend, path, *, where=None, clip=None):
        import pyogrio
        import shapely
        from pyproj import Transformer

        self.path, self.count = str(path), 0
        field, layer, transformers = entry["field"], entry.get("layer"), {}
        if entry["source"] == "habitats-nl":
            where = "bedekkingsPercentage = 100"
        if entry["source"] == "land-cover-sk":
            # Only a classified status polygon can supersede the older CORINE survey.
            where = "code_24 IS NOT NULL"
        biotopes = entry["source"] in ("open-biotopes-lu", "forest-biotopes-lu")
        columns = [field]
        if entry["source"] == "forest-register-lv":
            from . import forest_lv

            columns += forest_lv.SPECIES + forest_lv.SHARES
        western_lava = entry["source"] == "geology-is-west" and field == "jardmLandm"
        if western_lava:
            columns.append("magnKisilo")
        if entry["source"] == "natura-crete-gr":
            columns.append("habitatmix")
        if entry["source"] == "etak-ee" and layer != "E_304_lage_a":
            # The Shapefile driver evaluates its filter on the selected fields.
            columns.append("puis")
            if layer == "E_306_margala_a":
                where = "puis = 20"
            elif layer == "E_303_haritav_maa_a":
                where = "tyyp = 10 OR (tyyp = 20 AND puis = 10)"
        territory = {"pyrenees-geology-ad": "ad", "pyrenees-quaternary-ad": "ad", "gum-by": "by"}.get(entry["source"])
        if territory:
            places = json.loads(GROUND.with_name("countries.json").read_bytes())["countries"]
            ring = next(place["rings"][0] for place in places if place["iso"] == territory)
            window = shapely.intersection(shapely.box(*bounds), shapely.Polygon(ring))
            if window.area == 0:
                return
            bounds = window.bounds
            clip = shapely.Polygon(np.column_stack(mercator_m(*np.asarray(ring).T)))
        for name, source in vector_files(files, entry, path.parent, bounds):
            names = guek250_codes(source, legend) if entry["source"] == "geology-de" else {}
            options = {}
            with contextlib.ExitStack() as opened:
                if entry["source"] == "geology-it-100k":
                    from .italy import ispra_units

                    source, names = ispra_units(source, legend)
                    layer_of = layer
                    options = {"GFS_TEMPLATE": str(Path(__file__).with_name("ispra.gfs")), "DOWNLOAD_SCHEMA": "NO"}
                elif entry["source"] == "geology-rs":
                    from .serbia import geologic_units

                    source, names = geologic_units(source, legend)
                    layer_of = layer
                    options = {"DOWNLOAD_SCHEMA": "NO", "WRITE_GFS": "NO"}
                elif entry["source"] == "geology-lu":
                    layer_of = layer
                    options = {"GML_ATTRIBUTES_TO_OGR_FIELDS": "YES", "WRITE_GFS": "NO", "DOWNLOAD_SCHEMA": "NO"}
                    _, _, _, (ids, units) = pyogrio.raw.read(source, layer="GeologicUnit", columns=["gml_id", "name"],
                                                              read_geometry=False, **options)
                    names = {"#" + unit_id: legend(unit) for unit_id, unit in zip(ids, units)}
                elif entry["source"] in ("bedrock-mt", "deposits-mt"):
                    source, layer_of = str(source), layer
                    options = {"GFS_TEMPLATE": str(Path(__file__).with_name("malta.gfs")), "DOWNLOAD_SCHEMA": "NO"}
                elif name.endswith(".zip") or (layer and zipfile.is_zipfile(source)):
                    source, layer_of = opened.enter_context(zipped_vector(source, layer, path.parent))
                else:
                    source, layer_of = str(source), layer if name.endswith(".gpkg") else None
                # ARKOD's 2025 GeoPackage declares SRS 0; its edition metadata specifies HTRS96/TM.
                crs = "EPSG:3765" if entry["source"] == "arkod-hr" else pyogrio.read_info(source, layer=layer_of, **options)["crs"]
                if not crs and entry["source"] == "forest-biotopes-lu":
                    # The WBK Shapefile omits its projection. Survey manual §6.3 specifies Luxembourg 1930 / Gauss.
                    crs = "EPSG:2169"
                if crs not in transformers:
                    to_map = Transformer.from_crs("EPSG:4326", crs, always_xy=True)
                    transformers[crs] = (to_map.transform_bounds(*bounds, densify_pts=21),
                                         Transformer.from_crs(crs, "EPSG:3857", always_xy=True))
                box, to_tiles = transformers[crs]
                for skip in itertools.count(0, UNITS_CHUNK):
                    _, fids, wkb, fields = pyogrio.raw.read(source, layer=layer_of, columns=columns, bbox=box, where=where,
                                                            skip_features=skip, max_features=UNITS_CHUNK, return_fids=biotopes, **options)
                    if not len(wkb):
                        # A GeoJSON without features has no fields to unpack.
                        break
                    values, *extra = fields
                    if entry["source"] == "forest-register-lv":
                        values = forest_lv.categories(values, extra[:5], extra[5:])
                    if western_lava:
                        values = [f"{formation}/{silica or ''}" for formation, silica in zip(values, extra[0])]
                    codes = np.array([names[v] if v in names else names.setdefault(v, legend(v)) for v in values], np.int32)
                    if biotopes:
                        from .luxembourg import biotope_polygons

                        geometries = biotope_polygons(source, layer, fids, wkb)
                        codes[~(shapely.area(geometries) > 0)] = 0
                    else:
                        geometries = shapely.from_wkb(wkb)
                    if layer == "LANDSCAPE_LINE" and entry["source"] == "landscape-elements-lu":
                        # ASTA's standard hedge is 5 ground metres wide. The centrelines are in Web Mercator.
                        northing = shapely.get_y(shapely.centroid(geometries))
                        scale = np.cosh(northing / (tiles.EARTH_M / (2 * math.pi)))
                        geometries = shapely.buffer(geometries, 2.5 * scale, cap_style="flat")
                    keep = (codes > 0) & ~shapely.is_missing(geometries)
                    if layer == "nl_feldufergehoelze":
                        # The inventory groups hedges and copses. In LV95 metres, keep single strips
                        # at most one WorldCover cell wide and at least the CLMS linear-feature length.
                        ring = shapely.get_exterior_ring(shapely.oriented_envelope(geometries))
                        p, q, r = (shapely.get_point(ring, i) for i in range(3))
                        a, b = shapely.distance(p, q), shapely.distance(q, r)
                        keep &= (shapely.get_num_geometries(geometries) == 1) & (np.minimum(a, b) <= 10) & (np.maximum(a, b) >= 30)
                    if entry["source"] == "natura-crete-gr":
                        # A mosaic locates neither habitat separately.
                        keep &= np.array([not mix or legend(mix) == code for mix, code in zip(extra[0], codes)], bool)
                    if keep.any():
                        kept = shapely.transform(geometries[keep], lambda xy: np.stack(to_tiles.transform(xy[:, 0], xy[:, 1]), axis=-1))
                        selected = codes[keep]
                        if clip is not None:
                            kept = shapely.intersection(shapely.make_valid(kept), clip)
                            inside = shapely.area(kept) > 0
                            kept, selected = kept[inside], selected[inside]
                        if len(kept):
                            pyogrio.raw.write(self.path, geometry=shapely.to_wkb(kept), field_data=[selected, shapely.area(kept)],
                                              fields=["code", "area"], geometry_type="Unknown", crs="EPSG:3857", driver="GPKG",
                                              layer="units", append=self.count > 0)
                            self.count += len(kept)
                    if len(values) < UNITS_CHUNK:
                        break

    def within(self, box):
        import pyogrio
        import shapely

        if not self.count:
            return [], [], []
        _, _, wkb, (codes, areas) = pyogrio.raw.read(self.path, layer="units", columns=["code", "area"], bbox=box)
        return shapely.from_wkb(wkb), codes, areas


def guek250_codes(archive, legend):
    """Join the polygon's pet_id to the INSPIRE composition in BGR's accompanying workbook."""
    import pyogrio

    with zipfile.ZipFile(archive) as z, tempfile.TemporaryDirectory() as tmp:
        table = Path(tmp) / "guek250_petrographie_v03.xlsx"
        table.write_bytes(z.read(f"GUEK250/shape_v03/{table.name}"))
        _, _, _, (ids, rocks) = pyogrio.raw.read(table, layer="Tabelle1", columns=["pet_id", "inspire_material_gesamt"],
                                                 read_geometry=False)
    return {i: legend(rock) for i, rock in zip(ids, rocks)}


def vector_files(files, entry, scratch, bounds):
    """Keep an unpacked part beside the output only while it is being read."""
    if entry["source"] in ("habitats-be-vlg", "cross-border-cover-ro"):
        # The store holds the Shapefile components by digest. OGR needs their original sibling names.
        with tempfile.TemporaryDirectory(dir=scratch) as work:
            for part in entry["parts"]:
                (Path(work) / Path(part).name).symlink_to(Path(files[part]).resolve())
            if entry["source"] == "habitats-be-vlg":
                dataset = Path(work) / "bwk.vrt"
                dataset.write_bytes(Path(__file__).with_name("bwk.vrt").read_bytes())
            else:
                dataset = Path(work) / "rolclccs.shp"
            yield dataset.name, dataset
        return
    for name, source in sorted(files.items()):
        if entry["source"] == "forest-register-lv":
            from .forest_lv import districts

            yield from districts(source, bounds, scratch)
            continue
        if entry["source"] == "vineyards-me":
            from .montevitis import vineyard_mask

            with tempfile.TemporaryDirectory(dir=scratch) as work:
                mask = vineyard_mask(source, Path(work), bounds)
                if mask is not None:
                    yield mask.name, mask
            continue
        if entry["source"] == "soils-bg":
            # CMake's libarchive reads the institute's RAR-compressed Shapefile.
            stem = "soil_shp/soil_1_400_000"
            members = [stem + ext for ext in (".shp", ".shx", ".dbf", ".prj", ".cpg")]
            with tempfile.TemporaryDirectory(dir=scratch) as work:
                subprocess.run(["cmake", "-E", "tar", "xf", Path(source).resolve(), *members], cwd=work, check=True)
                shape = Path(work) / members[0]
                yield shape.name, shape
            continue
        with open(source, "rb") as head:
            # By its signature: a store file's name is the last part of its URL, which may have no suffix.
            packed = head.read(6) == b"7z\xbc\xaf\x27\x1c"
        if packed:
            with tempfile.TemporaryDirectory(dir=scratch) as work:
                # The store names the archive by its digest. Extract only the selected data file.
                subprocess.run(["7z", "e", "-t7z", "-r", "-aou", f"-o{work}", "--", str(source), entry["member"]],
                               check=True, stdout=subprocess.DEVNULL)
                datasets = [p for p in Path(work).iterdir() if p.suffix.lower() in (".gpkg", ".shp")]
                if len(datasets) != 1:
                    raise ValueError(f"{name}: expected one vector dataset matching {entry['member']}")
                yield datasets[0].name, datasets[0]
        else:
            yield name, source


@contextlib.contextmanager
def zipped_vector(archive, layer, scratch):
    """The named Shapefile in a zip, read in place, or the layer of its sole GeoPackage, unpacked into
    `scratch` while it is read: SQLite seeks, and a seek in a deflated member inflates it from its
    start. GDAL's braces allow extensionless store objects."""
    with zipfile.ZipFile(archive) as z:
        members = z.namelist()
        shapes = [name for name in members if layer and fnmatch.fnmatchcase(Path(name).name, f"{layer}.shp")]
        if len(shapes) > 1:
            raise ValueError(f"{archive}: multiple Shapefiles match {layer}.shp")
        if shapes:
            yield f"/vsizip/{{{archive}}}/{shapes[0]}", None
            return
        packages = [name for name in members if name.endswith(".gpkg")]
        if len(packages) != 1:
            raise ValueError(f"{archive}: expected {layer}.shp or one GeoPackage")
        with tempfile.TemporaryDirectory(dir=scratch) as work:
            yield z.extract(packages[0], work), layer


def municipal_boundary_li(files, scratch):
    """The surveyed territory of the LI municipalities in the bake, in tile metres."""
    import pyogrio
    import shapely
    from pyproj import Transformer

    polygons = []
    for archive in files.values():
        with zipped_vector(archive, "HG_Gemeindegrenze", scratch) as (source, layer):
            _, _, wkb, _ = pyogrio.raw.read(source, layer=layer, columns=[])
            polygons.extend(shapely.from_wkb(wkb))
    to_tiles = Transformer.from_crs(2056, 3857, always_xy=True)
    return shapely.transform(shapely.union_all(shapely.make_valid(polygons)), to_tiles.transform, interleaved=False)


def read_osm(path, legends, bounds, cliffs):
    """What the OSM file holds within `bounds`: the areas that each legend names, one Polygons per
    legend, and with `cliffs` the `natural=cliff` ways [(line in EPSG:3857, its `height` in metres or
    None)]. One pass, as a pass indexes every node of the file; only what meets `bounds` is kept, as the
    file is the extract of whole regions."""
    import osmium
    import shapely

    found, lines = [[] for _ in legends], []
    box = shapely.box(*bounds)
    # A cliff's face reaches tens of metres from its line, so a line just outside the box marks ground in it.
    near = shapely.box(*np.add(bounds, [-0.01, -0.01, 0.01, 0.01]))
    to_m = lambda xy: np.stack(mercator_m(xy[:, 0], xy[:, 1]), axis=-1)
    keys = sorted({key for legend in legends for tags, _ in legend.classes for key in tags})
    factory = osmium.geom.WKBFactory()
    # A store object has no file extension that names its format.
    osm = osmium.FileProcessor(osmium.io.File(str(path), "pbf")).with_locations()
    if keys:
        osm = osm.with_areas(osmium.filter.KeyFilter(*keys))
    kinds = osmium.osm.AREA | osmium.osm.WAY if cliffs else osmium.osm.AREA
    cliff = osmium.filter.TagFilter(("natural", "cliff")).enable_for(osmium.osm.WAY)
    for item in osm.with_filter(osmium.filter.EntityFilter(kinds)).with_filter(cliff):
        if item.is_way():
            try:
                points = [(node.lon, node.lat) for node in item.nodes]
            except osmium.InvalidLocationError:
                continue
            if len(points) < 2 or not shapely.intersects(line := shapely.linestrings(points), near):
                continue
            height = re.match(r"\s*(\d+(?:\.\d+)?)\s*m?\s*$", item.tags.get("height", ""))
            lines.append((shapely.transform(line, to_m), height and float(height[1])))
            continue
        tags = dict(item.tags)
        codes = [legend(tags) for legend in legends]
        if not any(codes):
            continue
        try:
            geometry = shapely.from_wkb(factory.create_multipolygon(item))
        except RuntimeError:
            continue
        if not shapely.intersects(geometry, box):
            continue
        geometry = shapely.transform(geometry, to_m)
        for code, out in zip(codes, found):
            if code:
                out.append((geometry, code))
    return [Polygons(polygons) for polygons in found], lines


class Bare:
    """An entry with `bare`: its step changes a texel only where no look of the year sees plants there: an
    NDVI at or above the top of the barren ramp. A mapped rock area is drawn coarser than its rock, and the steep
    slope beside a cliff line may be under a closed canopy. A winter look in terrain shadow is no reading,
    as for the colour: its red band reads next to nothing, so its NDVI is high on bare rock too. A look of
    spring or summer counts however dark, as a closed canopy is dark too."""

    def __init__(self, step):
        self.step = step

    def __call__(self, out, tile):
        plants = np.zeros(out.shape, bool)
        for q, look in tile.quarters.items():
            sees = colour.ndvi(look[..., 3]) >= colour.BARREN_RAMP[1]
            if q in colour.WINTER:
                sees &= ((look[..., :3] / 255.0) ** 2.2).mean(axis=-1) >= colour.DARK
            plants |= sees
        return np.where(plants, out, self.step(out, tile))


class CliffFace:
    """The rule `cliff-face`: ground within `reach_m` of a cliff line, or within its height where it has
    one, that the heights draw steeper than `steep_deg` takes `material` where the layer has a material
    of `on`. A grid of heights smears a cliff over the texels on both sides of its line, and a mapper
    draws the line at its top or along the coast at its foot, so the face is the steep ground on either
    side."""

    def __init__(self, entry, vocabulary, cliffs):
        import shapely

        self.code, self.on = vocabulary.material[entry["material"]], [vocabulary.material[name] for name in entry["on"]]
        self.steep = math.tan(math.radians(entry["steep_deg"]))
        self.lines = [line for line, _ in cliffs]
        self.reach_m = np.array([min(entry["reach_m"], height or math.inf) for _, height in cliffs])
        self.tree = shapely.STRtree(self.lines)

    def __call__(self, out, tile):
        import shapely
        from rasterio.features import rasterize

        t = tile.transform
        units = t.a / tile.texel
        x1, y0 = t.c + t.a * tiles.TILE, t.f + t.e * tiles.TILE
        far = self.reach_m.max(initial=0) * units
        found = self.tree.query(shapely.box(t.c - far, y0 - far, x1 + far, t.f + far))
        heights = tile.heights() if len(found) else None
        if heights is None:
            return out
        bands = [(shapely.buffer(self.lines[i], self.reach_m[i] * units), 1) for i in found]
        near = rasterize(bands, out_shape=out.shape, transform=t, dtype=np.uint8)
        rows, columns = np.gradient(heights, tile.texel)
        with np.errstate(invalid="ignore"):
            steep = np.hypot(rows, columns) >= self.steep
        at = (near == 1) & steep & np.isin(out, self.on)
        out = out.copy()
        out[at] = self.code
        return out


def raster(paths, transform, size=tiles.TILE, dtype=np.uint8):
    """The values of the rasters on the EPSG:3857 grid `transform`, nearest; 0 where they have none."""
    import rasterio
    from rasterio.warp import Resampling, reproject

    out = np.zeros((size, size), dtype)
    for path in paths:
        with rasterio.open(path) as src:
            reproject(rasterio.band(src, 1), out, dst_transform=transform, dst_crs="EPSG:3857", resampling=Resampling.nearest,
                      src_nodata=0, dst_nodata=0, init_dest_nodata=False)
    return out


class Raster:
    """A raster source: its legend's codes, and with `px_m`, its shores rounded. With `values`, a raster
    value is the native class that `values` names for it. With `member`, a zip's GeoTIFF is the one whose
    name it matches. A 16-bit raster is read as 16 bits, as its classes run past 255."""

    def __init__(self, entry, files, legend, vocabulary, scratch, mask=None):
        import shutil

        import rasterio

        self.paths, self.px_m, self.vocabulary = [], entry.get("px_m"), vocabulary
        for i, (name, path) in enumerate(sorted(files.items())):
            if entry["source"] == "land-cover-mk-sar":
                from . import sar_planina

                path = sar_planina.unpack(path, scratch / f"sar-planina-{i}.tif")
            elif name.lower().endswith(".zip"):
                # Reproject many tiles from the same TIFF. Seeking inside a deflated member reinflates it.
                with zipfile.ZipFile(path) as archive:
                    member, = [m for m in archive.namelist() if m.lower().endswith((".tif", ".tiff"))
                               and fnmatch.fnmatchcase(Path(m).name, entry.get("member", "*"))]
                    path = scratch / f"{entry['source']}-{i}.tif"
                    with archive.open(member) as src, path.open("wb") as dst:
                        shutil.copyfileobj(src, dst, 1 << 20)
            self.paths.append(path)
        widths = []
        for path in self.paths:
            with rasterio.open(path) as src:
                widths.append(np.dtype(src.dtypes[0]))
        self.dtype = np.result_type(np.uint8, *widths)
        self.table = legend.table(entry.get("values"), np.iinfo(self.dtype).max + 1)
        self.native = partial(raster, self.paths, dtype=self.dtype)
        self.mask = mask
        self.accepted = entry.get("mask", {}).get("values", [])

    def __call__(self, tile):
        codes = self.table[self.native(tile.transform)]
        if self.px_m:
            codes = self.vocabulary.round_shores(codes, self.px_m, tile.texel)
        if self.mask is not None:
            codes[~np.isin(self.mask.native(tile.transform), self.accepted)] = 0
        return codes


class Map:
    """One source of the chain: its codes on a tile joined by its combine rule. With `reach_m`, where
    it names nothing, its nearest code within that reach refines the texel."""

    def __init__(self, propose, rule, fine, keep=(), reach_m=0):
        self.propose, self.rule, self.fine, self.keep, self.reach_m = propose, rule, fine, keep, reach_m

    def __call__(self, out, tile):
        out = combine(out, self.propose(tile), self.rule, self.fine, self.keep)
        return combine(out, self.propose.near(tile, self.reach_m), "refine", self.fine) if self.reach_m else out


class SurfaceLithology:
    """An explicit unknown surface hides buried rock. Its mapped codes are offset by one so that
    unknown and ground outside the mapped polygons remain distinct during rasterization."""

    def __init__(self, propose):
        self.propose = propose

    def __call__(self, out, tile):
        surface = self.propose(tile)
        return np.where((surface != 0) & (surface != CODES - 1), surface - 1, out)


class Heath:
    """The rule `satellite-heath`: heath where, in summer's quarter or spring's where summer saw nothing,
    the ground reflects as much red as green while its NDVI is high and near the year's highest; on
    calcareous rock (`spring_on`), only where spring saw no green grass or snow hid it."""

    def __init__(self, entry, vocabulary):
        self.entry, self.code = entry, vocabulary.material[entry["material"]]
        self.on = [vocabulary.material[name] for name in entry["on"]]
        self.lime = [vocabulary.lithology[name] for name in entry["spring_on"]]

    def __call__(self, out, tile):
        e, q = self.entry, tile.quarters
        texels = np.where((q[3][..., 3] > 0)[..., None], q[3], q[2])
        refl, spring = (texels[..., :3] / 255.0) ** 2.2, (q[2][..., :3] / 255.0) ** 2.2
        ndvi = (texels[..., 3] - 1.0) / 127 - 1
        heath = ((texels[..., 3] > 0) & (refl[..., 1] < e["green_red"] * refl[..., 0]) & (ndvi >= e["ndvi"])
                 & (ndvi >= (tile.most - 1.0) / 127 - 1 - e["peak"])
                 & ((q[2][..., 3] <= colour.SNOW_MARK) | (spring[..., 1] < e["spring_green_red"] * spring[..., 0])
                    | ~np.isin(tile.rock, self.lime))
                 & np.isin(out, self.on))
        out = out.copy()
        out[heath] = self.code
        return out


class CzechBedrock:
    """The national map omits superficial deposits that EGDI maps above the same bedrock.
    Both maps use the Czech legend key: n_leg_id 112 in GEOČR500 is GU112 in EGDI."""

    def __init__(self, bedrock, egdi, bounds, legend, path):
        self.bedrock = bedrock
        entry = {"source": "egdi-geology", "layer": "GeologicUnitView", "field": "geolunitid"}
        units = {f"GU{int(native):03}": rock for native, rock in legend.classes}
        self.surface = Units(egdi, entry, bounds, lambda value: units.get(value, 0), path, where="country = 'CZ-CGS'")

    def __call__(self, tile):
        rock = self.bedrock(tile)
        return np.where(rock == self.surface(tile), rock, 0)


class Survey:
    """The sources of one `survey`, coarsest first: at each texel the finest that names a class proposes."""

    def __init__(self, propose):
        self.sources = [propose]

    def __call__(self, tile):
        result = self.sources[0](tile)
        for propose in self.sources[1:]:
            proposed = propose(tile)
            result = np.where(proposed != 0, proposed, result)
        return result


def chain(layer, ground, vocabulary, files, bounds, osm=None):
    """The steps of `layer` (`material` or `lithology`) for the sources that the step reads.
    `files(source)` gives the files of a source, None for one it does not read; `osm` is the OSM file.
    A material's authority keeps the water. The units of the vector sources go to a folder of
    `TMPDIR`, which the engine removes when the step ends."""
    spec, codes = ground[layer], getattr(vocabulary, layer)
    fine, keep = refinements(spec["refines"], codes), [vocabulary.water] if layer == "material" else []
    entries = [entry for entry in spec["sources"] if (osm if entry["source"] == "osm-planet" else files(entry["source"]) is not None)]
    on_osm = [Legend(entry["legend"], codes) for entry in entries if entry.get("protocol") == "osm"]
    cliffs = any(entry.get("rule") == "cliff-face" for entry in entries)
    burnt, cliff_lines = read_osm(osm, on_osm, bounds, cliffs) if on_osm or cliffs else ([], [])
    burnt = iter(burnt)
    steps, scratch = [], tempfile.mkdtemp(prefix="ground-")
    surveys = {}
    masks = {}
    needed_masks = {entry["mask"]["source"] for entry in entries if "mask" in entry}
    for index, entry in enumerate(entries):
        if entry.get("rule") == "satellite-heath":
            steps.append(Heath(entry, vocabulary))
            continue
        if entry.get("rule") == "cliff-face":
            steps.append(bare(entry, CliffFace(entry, vocabulary, cliff_lines)))
            continue
        survey = entry.get("survey")
        surface = survey == "egt-surface" or (layer == "lithology" and any(name == "unknown" for _, name in entry["legend"]["classes"]))
        encoding = {name: code + 1 for name, code in codes.items()} if surface else codes
        legend, protocol, found = Legend(entry["legend"], encoding), entry["protocol"], files(entry["source"])
        if survey == "egt-surface" and entry["field"] in ("lito200", "litoloogia"):
            # Thin drift and outcrops supersede coarser deposits while keeping the bedrock palette.
            legend.exact.update({"20000": CODES - 1, "30000": CODES - 1})
        if entry["source"] in ("arkod-hr", "land-cover-sk"):
            # An unrendered class within the newer survey still masks the older survey.
            # The reserved byte matches no material refinement.
            identify = legend
            legend = lambda value, identify=identify: identify(value) or CODES - 1
        if protocol == "osm":
            propose = next(burnt)
        elif protocol == "raster":
            mask = entry.get("mask")
            if mask and mask["source"] not in masks:
                continue
            propose = Raster(entry, found, legend, vocabulary, Path(scratch), masks[mask["source"]] if mask else None)
            if entry["source"] in needed_masks:
                # The survey and its dependent map sample the same native pixels on this tile.
                propose.native = lru_cache(maxsize=1)(propose.native)
                masks[entry["source"]] = propose
        else:
            path = Path(scratch) / f"units-{index}.gpkg"
            if entry["source"] == "swisstlm3d-li":
                boundary = municipal_boundary_li(files("cadastre-li") or {}, scratch)
                propose = Units(found, entry, bounds, legend, path, clip=boundary)
            else:
                propose = Units(found, entry, bounds, legend, path)
        if entry["source"] == "geology-cz":
            propose = CzechBedrock(propose, files("egdi-geology") or {}, bounds, legend, Path(scratch) / "cz-surface.gpkg")
        if survey in surveys:
            surveys[survey].sources.append(propose)
            continue
        if survey:
            propose = surveys[survey] = Survey(propose)
        if surface:
            steps.append(SurfaceLithology(propose))
            continue
        protected = keep
        if "on" in entry:
            protected = keep + [code for name, code in codes.items() if name not in entry["on"]]
        compatible = fine
        if entry["source"] == "physical-blocks-bg":
            # A single orchard block can include woodland.
            compatible = fine.copy()
            compatible[codes["orchard"], codes["forest"]] = False
        elif entry["source"] == "cross-border-cover-ro":
            compatible = fine.copy()
            compatible[codes["marsh"], [codes["grassland"], codes["sparse"]]] = True
        elif entry["source"] == "land-cover-mk-sar":
            # Transitional scrub includes meadows undergoing succession.
            compatible = fine.copy()
            compatible[codes["scrub"], codes["grassland"]] = True
        elif entry["source"] == "topo50-lv":
            compatible = refinements({"sand": ["sparse"], "marsh": ["bog", "wet-grassland"]}, codes)
        elif entry["source"] == "forest-register-lv":
            compatible = fine.copy()
            woodland = [codes[name] for name in ("broadleaf-forest", "needleleaf-forest", "mixed-forest")]
            compatible[np.ix_(woodland, woodland)] = True
            compatible[codes["marsh"], [codes["bog"], codes["wet-grassland"]]] = True
            compatible[codes["heath"], [codes["grassland"], codes["scrub"]]] = True
        elif entry["source"] in ("open-biotopes-lu", "forest-biotopes-lu"):
            grass = ["grassland", "pasture", "rough-grass", "wet-grassland"]
            rock = ["sparse", "bare-soil", "bare-rock", "scree"]
            compatible = refinements({
                "rough-grass": grass, "wet-grassland": grass, "heath": [*grass, "scrub", "sparse"],
                "bog": ["marsh", "wet-grassland", "heath"], "marsh": [*grass, "bog"],
                "scree": rock, "bare-rock": rock,
                "broadleaf-forest": ["forest", "mixed-forest", "needleleaf-forest"],
            }, codes)
        elif entry["source"] == "land-use-lu":
            woodland = ["forest", "needleleaf-forest", "mixed-forest", "broadleaf-forest"]
            fields = ["grassland", "arable", "pasture"]
            compatible = refinements({
                "needleleaf-forest": woodland, "mixed-forest": woodland, "broadleaf-forest": woodland,
                "arable": fields, "pasture": fields, "vineyard": fields, "orchard": [*fields, *woodland],
                "bare-rock": ["sparse", "bare-soil"], "rough-grass": ["grassland", "pasture"],
                "heath": ["scrub", "rough-grass", "grassland", "sparse"],
            }, codes)
        elif entry["source"] == "walous-be-wal":
            # Tall crowns identify leaf type within woodland, including mixed stands. Herb cover
            # can correct a field edge but does not displace a surveyed orchard, pasture or habitat.
            woodland = ["forest", "mixed-forest", "broadleaf-forest", "needleleaf-forest"]
            compatible = refinements({"broadleaf-forest": woodland, "needleleaf-forest": woodland,
                                      "grassland": [*woodland, "arable"], "arable": [*woodland, "grassland"]}, codes)
        elif entry["source"] == "vegetation-is":
            compatible = fine.copy()
            compatible[codes["heath"], [codes["scrub"], codes["grassland"]]] = True
            compatible[codes["marsh"], codes["wet-grassland"]] = True
        elif entry["source"] == "habitats-fo":
            grass = ["grassland", "rough-grass"]
            compatible = refinements({"pasture": grass, "marsh": [*grass, "heath"], "heath": [*grass, "scrub"],
                                      "bare-rock": ["sparse"]}, codes)
        elif entry["source"] == "grpk-lt":
            compatible = refinements({"sand": ["sparse"], "marsh": ["grassland", "wet-grassland"]}, codes)
        elif entry["source"] == "natura-lt":
            # The older bog polygons only refine ground that still has wet cover.
            compatible = fine.copy()
            compatible[codes["bog"]] = False
            compatible[codes["bog"], [codes["marsh"], codes["wet-grassland"]]] = True
        elif entry["source"] == "protected-biotopes-ax":
            compatible = refinements({"broadleaf-forest": ["forest", "mixed-forest", "needleleaf-forest"],
                                      "marsh": ["bog"], "scree": ["sparse"]}, codes)
        elif entry["source"] == "swisstlm3d-li":
            compatible = fine.copy()
            woody_or_open = ["forest", "mixed-forest", "needleleaf-forest", "broadleaf-forest", "grassland", "heath"]
            compatible[codes["scrub"], [codes[name] for name in woody_or_open]] = True
        steps.append(bare(entry, Map(propose, entry["combine"], compatible, protected, entry.get("reach_m", 0))))
    return steps


def bare(entry, step):
    return Bare(step) if entry.get("bare") else step


def entry_of(source, ground, index=None):
    """The entry of `source` with a captured protocol: the one at `index`, the material's entries
    first, or else the first."""
    if index is not None:
        entry = (ground["material"]["sources"] + ground["lithology"]["sources"])[index]
        if entry["source"] != source:
            raise ValueError(f"entry {index} of {GROUND.name} is {entry['source']}, not {source}")
        return entry
    for layer in ("material", "lithology"):
        for entry in ground[layer]["sources"]:
            if entry["source"] == source and (source in ("bare-ground-ax", "cadastre-hr", "mires-by", "glc-fcs30d-by") or entry.get("protocol") in CAPTURED):
                return entry
    raise ValueError(f"{source} is no captured source of {GROUND.name}")


def fetch(source, bounds, out, zoom, ground=None, archive=None, work=None, index=None):
    """The capture of `source` over the bounds into `out`; an `archive-features` source reads the zip
    `archive` and unpacks it into `work`. Vector features are simplified by a quarter of a texel at the
    equator of `zoom`: less than a texel shows."""
    from .. import data_registry

    ground = ground or json.loads(GROUND.read_text())
    entry = entry_of(source, ground, index)
    out.mkdir(parents=True, exist_ok=True)
    tolerance = 360 / ((1 << zoom) * tiles.TILE) / 4
    if source == "bare-ground-ax":
        from .scalgo import fetch_windows

        fetch_windows(data_registry.SOURCES[source], entry, bounds, out)
    elif source == "glc-fcs30d-by":
        from . import glc_fcs30d

        glc_fcs30d.capture(data_registry.SOURCES[source]["fetch"]["url"], bounds, out)
    elif source == "mires-by":
        from . import peatlands_by

        peatlands_by.fetch(data_registry.SOURCES[source]["fetch"]["url"], bounds, out)
    elif source == "cadastre-hr":
        from .croatia import fetch_cadastre

        fetch_cadastre(data_registry.SOURCES[source]["fetch"]["url"], entry, bounds, out)
    elif entry["protocol"] == "archive-features":
        if source == "swisstlm3d-li":
            # A large bake can include Switzerland. Capture only the LI window of the shared package.
            west, south, east, north = data_registry.SOURCES[source]["extent"]
            bounds = [max(west, bounds[0]), max(south, bounds[1]), min(east, bounds[2]), min(north, bounds[3])]
        fetch_archive(archive, work, entry, bounds, out, tolerance)
    elif entry["protocol"] == "asig-kml":
        from . import asig

        asig.fetch(data_registry.SOURCES[source], entry, bounds, out, tolerance)
    elif entry["protocol"] == "bgt-features":
        from .bgt import fetch_bgt

        fetch_bgt(data_registry.SOURCES[source]["fetch"]["url"], entry, bounds, out)
    else:
        url = data_registry.SOURCES[source]["fetch"]["url"]
        fetch_features(url, entry, bounds, out, tolerance, Legend(entry["legend"], collections.defaultdict(int)))


class Refused(Exception):
    """An answer that no try changes, as an ArcGIS error with a 4xx code."""


def get(url, params=None, data=None, check=None, timeout=300, transient=()):
    """The body of the answer to a GET with `params`, or to a POST of the form `data`. A failed or cut
    try, a 5xx answer, a 4xx answer whose code is in `transient` or a body that `check` refuses with
    ValueError is tried again, TRIES in all, after 2, 4, 8 … seconds. Another 4xx answer, or `Refused`
    from `check`, fails at once."""
    import http.client
    from urllib.error import HTTPError
    from urllib.request import Request

    from .. import planner_runtime as runtime

    query = f"?{urllib.parse.urlencode(params)}" if params else ""
    body = urllib.parse.urlencode(data).encode() if data else None
    for attempt in range(TRIES):
        try:
            with runtime.open_url(Request(url + query, data=body), timeout=timeout) as response:
                answer = response.read()
            if check:
                check(answer)
            return answer
        except (OSError, http.client.HTTPException, ValueError) as error:
            final = isinstance(error, HTTPError) and error.code < 500 and error.code not in transient
            if final or attempt == TRIES - 1:
                raise
            print(f"{url}: {error}; again in {2 << attempt} s", file=sys.stderr, flush=True)
            time.sleep(2 << attempt)


def write(target, body):
    """Write a file of a capture whole and on disk, so that a resumed capture skips only whole files."""
    part = target.with_name(target.name + ".part")
    with open(part, "wb") as stream:
        stream.write(body)
        stream.flush()
        os.fsync(stream.fileno())
    part.replace(target)
    print(f"{target.parent.name} {target.name}", file=sys.stderr, flush=True)


def positions(out, meaning):
    """Keep the pages of a resumed capture only while `meaning`, what a page number stands for, is the
    same as when they were written; else they go."""
    marker = out / ".positions"
    if marker.exists() and marker.read_text() != meaning:
        for page in out.glob("features-*.geojson"):
            page.unlink()
    write(marker, meaning.encode())


def arcgis(body):
    """The JSON of an ArcGIS answer, which reports an error with status 200: `Refused` for a 4xx code,
    as an invalid `where`, else ValueError."""
    found = json.loads(body)
    if "error" in found:
        code = found["error"].get("code") if isinstance(found["error"], dict) else None
        raise (Refused if isinstance(code, int) and 400 <= code < 500 else ValueError)(f"ArcGIS: {found['error']}")
    return found


def fetch_features(url, entry, bounds, out, tolerance, legend):
    """The features of the layer at `url` that meet the bounds and whose `field` the legend may name, as
    GeoJSON in EPSG:4326 with that field: `features-NNNNN.geojson`, FEATURE_BATCH by object id each,
    three requests at a time. A batch that lacks ids, as past the service's transfer limit, asks again
    for those. An id that the service no longer has is left out, up to VANISHED of the ids."""
    west, south, east, north = bounds
    if entry.get("source") in ("mlp-pl", "wetlands-ad", "topo20-fo-surface", "natura-lt"):
        # These class fields are ArcGIS integers. LIKE on a number is invalid.
        where = f"{entry['field']} IN ({','.join(str(int(code)) for code, _ in legend.classes)})"
    elif entry.get("source") == "protected-biotopes-ax":
        # The provincial service accepts a spatial query for its whole small layer.
        where = "1=1"
    else:
        where = legend.where(entry["field"])
    found = arcgis(get(f"{url}/query", data={
        "where": where, "geometry": f"{west},{south},{east},{north}",
        "geometryType": "esriGeometryEnvelope", "inSR": 4326, "spatialRel": "esriSpatialRelIntersects",
        "returnIdsOnly": "true", "f": "json"}, check=arcgis))
    key, ids = found["objectIdFieldName"], sorted(found["objectIds"] or [])
    positions(out, hashlib.sha256(",".join(map(str, ids)).encode()).hexdigest())
    vanished = []

    def query(form):
        try:
            return arcgis(get(f"{url}/query", data=form | {"f": "geojson"}, check=arcgis))["features"]
        except Refused:
            # Ozols fails to write some polygons as GeoJSON, but writes them as Esri JSON.
            found = arcgis(get(f"{url}/query", data=form | {"f": "json"}, check=arcgis))["features"]
            return [{"type": "Feature", "properties": feature["attributes"], "geometry": esri_polygon(feature.get("geometry"))}
                    for feature in found]

    def batch(i):
        target = out / f"features-{i // FEATURE_BATCH:05}.geojson"
        if target.exists():
            return
        features, wanted = [], ids[i:i + FEATURE_BATCH]
        while wanted:
            found = query({"objectIds": ",".join(map(str, wanted)), "outFields": f"{key},{entry['field']}",
                           "outSR": 4326, "geometryPrecision": 6, "maxAllowableOffset": f"{tolerance:.8f}"})
            got = {feature["properties"][key] for feature in found} & set(wanted)
            if not got:
                vanished.extend(wanted)
                if len(vanished) > VANISHED * len(ids):
                    raise RuntimeError(f"{url}: {len(vanished)} of {len(ids)} ids are gone since the capture listed them")
                break
            features += [feature for feature in found if feature["properties"][key] in got]
            wanted = [i for i in wanted if i not in got]
        write(target, json.dumps({"type": "FeatureCollection", "features": features}).encode())

    with ThreadPoolExecutor(3) as pool:
        list(pool.map(batch, range(0, len(ids), FEATURE_BATCH)))
    if vanished:
        print(f"{url}: {len(vanished)} ids are gone since the capture listed them", file=sys.stderr, flush=True)


def esri_polygon(geometry):
    """The GeoJSON polygon of an Esri polygon, or None: its clockwise rings bound it, the others are
    holes. A thinned ring can cross itself, so each is made valid first."""
    import shapely
    from shapely.geometry import mapping

    rings = [ring for ring in (geometry or {}).get("rings", []) if len(ring) >= 4]
    clockwise = lambda ring: sum(x0 * y1 - x1 * y0 for (x0, y0, *_), (x1, y1, *_) in zip(ring, ring[1:])) < 0
    union = lambda kept: shapely.union_all([shapely.make_valid(shapely.Polygon(ring)) for ring in kept])
    shape = shapely.difference(union(filter(clockwise, rings)), union(itertools.filterfalse(clockwise, rings)))
    polygons = [part for part in shapely.get_parts(shape) if isinstance(part, shapely.Polygon) and not part.is_empty]
    return mapping(shapely.MultiPolygon(polygons)) if polygons else None


def fetch_archive(archive, work, entry, bounds, out, tolerance):
    """The features of the layer `layer` of the indexed vector dataset in the zip `archive` that meet
    the bounds and whose `field` the legend may name, as GeoJSON in EPSG:4326 with that field, simplified
    by `tolerance` degrees: `features-NNNNN.geojson`, ARCHIVE_PAGE each in the order of their ids. The
    file is read from its copy in `work`: a read in a deflated member inflates it from its start."""
    layers = [entry["layer"]]
    dataset = {
        "geology-nl": "GKNederlandGeolVlak.gpkg",
        "geology-ch": "GC-V-CH/de/GeoCover_CH.gpkg",
        "land-cover-de": "lbm-de_2024/LBMDE.gpkg",
        "land-cover-lu": "LandCover_vector_2018_2021_2024_gdb/LandCover_Luxembourg_2018_2021_2024.gdb",
        "soils-lt": "Dirv_DR10LT/DIRV_DB10LT.gdb",
        "topo50-lv": "Topo50_2_izd_ArcGis_File_Db/Topo50_cikls_2.gdb",
    }.get(entry["source"])
    if entry["source"] == "land-cover-hr":
        from .croatia import topographic_cover

        path = topographic_cover(archive, work)
    elif entry["source"] == "gum-by":
        from . import gum

        path = gum.unpack(archive, work)
    elif entry["source"] == "land-cover-it-52":
        from .italy import tuscany_shape

        path = tuscany_shape(archive, work, entry["layer"])
    elif entry["source"] == "grpk-lt":
        path = unpack(archive, work, "GRPK_Open_SHP", entry["layer"] + ".*")
        layers = sorted(shp.stem for shp in Path(path).glob(entry["layer"] + ".shp"))
        if not layers:
            raise ValueError(f"{archive}: no GRPK polygon layers")
    else:
        path = unpack(archive, work, dataset)
    for page in out.glob("features-*.geojson"):
        page.unlink()
    if entry["source"] == "living-england":
        layers = [f"{entry['layer']}{zone:02}" for zone in range(1, 14)]
    page_numbers = itertools.count()
    for layer in layers:
        archive_layer(path, layer, entry, bounds, out, tolerance, page_numbers)


def archive_layer(path, layer, entry, bounds, out, tolerance, page_numbers):
    import pyogrio
    import shapely
    from pyproj import Transformer

    field = entry["field"]
    crs = pyogrio.read_info(path, layer=layer)["crs"]
    box = Transformer.from_crs("EPSG:4326", crs, always_xy=True).transform_bounds(*bounds, densify_pts=21)
    paired = entry["source"] == "land-cover-de"
    columns = [field, "LN_AKT"] if paired else [field]

    if entry["source"] == "ar50-no":
        columns = ["artype", "artreslag", "arjordbr", "arveget"]

    def native(values, extra):
        if entry["source"] == "ar50-no":
            tree, farm, vegetation = extra
            # Forest and wooded mire share the tree legend. 98 is NIBIO's inapplicable class.
            return np.select([np.isin(values, [30, 60]), values == 20, values == 50],
                             [tree, farm, vegetation], default=98)
        return np.array([f"{cover}/{use}" for cover, use in zip(values, extra[0])]) if paired else values

    quality = {
        "living-england": ["Relblty", "Mixd_Sg"],
        "priority-habitats-england": ["PrimSource"],
        "vegetation-is": ["grodurthekja"],
    }.get(entry["source"], [])
    _, ids, _, (values, *flags) = pyogrio.raw.read(path, layer=layer, columns=[*columns, *quality], bbox=box,
                                                  read_geometry=False, return_fids=True)
    if entry["source"] == "vegetation-is":
        # A slash denotes a mosaic. Cover class 1 identifies substrate, 4 and 5 well-vegetated ground.
        single = np.array([bool(v and "/" not in v) for v in values], bool) & np.isin(flags[0], [1, 4, 5])
        ids, values = ids[single], values[single]
    values = native(values, flags)
    if entry["source"] == "living-england":
        reliable = np.isin(flags[0], ["High", "Very High"]) & (flags[1] == "Unlikely")
        ids, values = ids[reliable], values[reliable]
    if entry["source"] == "priority-habitats-england":
        surveyed = np.array([bool(v and v.strip()) for v in flags[0]], bool)
        ids, values = ids[surveyed], values[surveyed]
    named = Legend(entry["legend"], collections.defaultdict(lambda: 1))
    ids = np.sort(ids[np.array([named(value) > 0 for value in values], bool)])
    to_degrees = Transformer.from_crs(crs, "EPSG:4326", always_xy=True)
    for start in range(0, len(ids), ARCHIVE_PAGE):
        _, _, wkb, (values, *extra) = pyogrio.raw.read(path, layer=layer, columns=columns, fids=ids[start:start + ARCHIVE_PAGE])
        values = native(values, extra)
        degrees = shapely.transform(shapely.from_wkb(wkb), lambda xy: np.stack(to_degrees.transform(xy[:, 0], xy[:, 1]), axis=-1))
        geometries = shapely.transform(shapely.simplify(degrees, tolerance), lambda xy: np.round(xy, 6))
        write(out / f"features-{next(page_numbers):05}.geojson", json.dumps({"type": "FeatureCollection", "features": [
            {"type": "Feature", "geometry": json.loads(geometry), "properties": {field: value}}
            for geometry, value in zip(shapely.to_geojson(geometries).tolist(), values.tolist())]}).encode())


def unpack(archive, work, dataset=None, pattern="*"):
    """The selected vector dataset or sole GeoPackage/FileGDB, unpacked into `work` once:
    `.complete` marks a whole copy, which every later capture reads without the zip. A file already
    there with its size stays, so a stopped unpack resumes."""
    import shutil

    if (work / ".complete").is_file():
        if dataset:
            return str(work / Path(dataset).name)
        (top,) = [path for path in work.iterdir() if path.name.endswith((".gpkg", ".gdb"))]
        return str(top)
    with zipfile.ZipFile(archive) as z:
        if dataset:
            # Archives can nest the selected dataset and use Windows path separators.
            members = []
            for member in z.infolist():
                name = member.filename.replace("\\", "/")
                if member.is_dir() or not fnmatch.fnmatchcase(Path(name).name, pattern):
                    continue
                if name == dataset or name.startswith(dataset + "/"):
                    members.append((Path(dataset).name + name[len(dataset):], member))
        else:
            members = [(m.filename, m) for m in z.infolist()
                       if not m.is_dir() and m.filename.split("/")[0].endswith((".gpkg", ".gdb"))]
        tops = {name.split("/")[0] for name, _ in members}
        if len(tops) != 1 or any(".." in name.split("/") for name, _ in members):
            raise ValueError(f"{archive}: the zip holds not one GeoPackage or FileGDB but {sorted(tops)}")
        missing = [(work / name, m) for name, m in members
                   if not (work / name).is_file() or (work / name).stat().st_size != m.file_size]
        needed = sum(member.file_size for _, member in missing)
        disk = next(path for path in [work, *work.parents] if path.exists())
        if missing and (free := shutil.disk_usage(disk).free) < needed + RESERVE:
            raise RuntimeError(f"{disk} has {free / 2**30:.1f} GiB free; the copy of {Path(archive).name} needs "
                               f"{needed / 2**30:.1f} GiB more and keeps {RESERVE / 2**30:.0f} GiB free. Free space on "
                               f"that disk, or set OBC_DATA_STORE to a store on a disk with more space")
        for target, member in missing:
            target.parent.mkdir(parents=True, exist_ok=True)
            part = target.with_name(target.name + ".part")
            with z.open(member) as source, open(part, "wb") as stream:
                shutil.copyfileobj(source, stream, 1 << 20)
                stream.flush()
                os.fsync(stream.fileno())
            part.replace(target)
    # After every member is on disk, so a power cut leaves no damaged copy marked whole.
    write(work / ".complete", b"")
    return str(work / tops.pop())
