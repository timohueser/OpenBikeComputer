"""The ground sources of ground.json: the legends' matchers, the combine rules, the satellite's heath,
the lithology chain, and one captured sample of each national map through its capture and reader."""

import collections
import io
import json
import math
import tempfile
import unittest
import urllib.parse
import zipfile
from pathlib import Path
from unittest import mock

import numpy as np
import pyogrio
import shapely
from pyproj import Transformer

from tools import planner_geo as geo
from tools.trailview import sources, tiles

VOCABULARY = sources.Vocabulary(json.loads(Path("data/trailview/materials.json").read_text()))
M, L = VOCABULARY.material, VOCABULARY.lithology
GROUND = json.loads(Path("data/trailview/ground.json").read_text())
CAPTURED = Path("fixtures/sources/trailview-ground")


class LegendTest(unittest.TestCase):
    def test_each_matcher_finds_its_class_and_none_is_0(self):
        legend = lambda match, classes: sources.Legend({"match": match, "classes": classes}, M)
        code = legend("code", [["10", "forest"], ["dolomite/dolostone", "heath"], ["chalk", "bog"]])
        self.assertEqual([code(10), code("dolomite/dolostone"), code("http://inspire.ec.europa.eu/codelist/LithologyValue/chalk"),
                          code("11"), code(None)], [M["forest"], M["heath"], M["bog"], 0, 0])
        prefix = legend("prefix", [["F4", "heath"], ["E5", "rough-grass"], ["E5.3", "bracken"]])
        self.assertEqual([prefix("F4.11"), prefix("E5.31"), prefix("E5.1"), prefix("J1")], [M["heath"], M["bracken"], M["rough-grass"], 0])
        word = legend("word", [["bog", "bog"], ["heath", "heath"], ["wet heath", "scrub"]])
        self.assertEqual([word("Heath and bog"), word("Blanket Bog with heath"), word("Wet Heath"), word("Lake")],
                         [M["heath"], M["bog"], M["scrub"], 0], "the earliest word, the longest on a tie")
        qualified = sources.Legend({"match": "word", "classes": [["arcilla", "marl-clay"], ["caliza", "limestone"]],
                                    "qualifier": {"word": "abigarrad", "within": 3, "class": "variegated-marl"}}, L)
        self.assertEqual([qualified("Arcillas abigarradas"), qualified("Calizas y arcillas abigarradas"),
                          qualified("Tramos abigarrados"), qualified("Arcillas rojas abigarradas")],
                         [L["variegated-marl"], L["limestone"], L["variegated-marl"], L["marl-clay"]],
                         "the qualifier right after the earliest word, or alone")
        tags = legend("tags", [[{"natural": "wetland", "wetland": "bog"}, "bog"], [{"natural": "heath"}, "heath"]])
        self.assertEqual([tags({"natural": "wetland", "wetland": "bog"}), tags({"natural": "wetland"}), tags({"natural": "heath", "x": "y"})],
                         [M["bog"], 0, M["heath"]])


class SpreadTest(unittest.TestCase):
    def test_each_step_reaches_one_row_or_column(self):
        index = np.zeros((5, 5), np.uint8)
        index[2, 2] = 7
        row, column = np.indices(index.shape)
        distance = abs(row - 2) + abs(column - 2)
        for steps in (1, 2):
            with self.subTest(steps=steps):
                actual = sources.spread(index, index == 0, 0, steps=steps)
                np.testing.assert_array_equal(actual, np.where(distance <= steps, 7, 0))


class CombineTest(unittest.TestCase):
    def test_cretan_habitat_mosaics_only_contribute_a_shared_material(self):
        entry = next(row for row in GROUND["material"]["sources"] if row["source"] == "natura-crete-gr")
        bounds = [24, 35, 24.01, 35.01]
        pairs = [("9290", "9540"), ("5420", "9540"), ("5420", None), ("9290", "unmapped")]
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "habitats.geojson"
            pyogrio.raw.write(path, geometry=shapely.to_wkb([shapely.box(*bounds)] * len(pairs)),
                              fields=["habitat4", "habitatmix"], field_data=[np.array(col, object) for col in zip(*pairs)],
                              geometry_type="Polygon", crs="EPSG:4326", driver="GeoJSON")
            units = sources.Units({path.name: path}, entry, bounds, sources.Legend(entry["legend"], M), path.with_suffix(".gpkg"))
            _, codes, _ = units.within((-2e7, -2e7, 2e7, 2e7))
            self.assertCountEqual(codes, [M["needleleaf-forest"], M["sclerophyllous-scrub"]])

    def test_a_capture_without_features_proposes_nothing(self):
        entry = next(row for row in GROUND["material"]["sources"] if row["source"] == "mires-by")
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "features-00000.geojson"
            path.write_text('{"type": "FeatureCollection", "features": []}')
            units = sources.Units({path.name: path}, entry, [27, 52, 27.1, 52.1], sources.Legend(entry["legend"], M), path.with_suffix(".gpkg"))
            self.assertEqual(units.count, 0)

    def test_an_authority_takes_what_it_names_but_the_water_and_a_refinement_only_what_it_names_more_precisely(self):
        fine = sources.refinements(GROUND["material"]["refines"], M)
        out = np.array([M["grassland"], M["inland-water"], M["forest"], M["heath"]], np.uint8)
        proposed = np.array([M["pasture"], M["pasture"], 0, M["pasture"]], np.uint8)
        self.assertEqual(sources.combine(out, proposed, "authority", fine, [M["inland-water"]]).tolist(),
                         [M["pasture"], M["inland-water"], M["forest"], M["pasture"]])
        proposed = np.array([M["pasture"], M["pasture"], M["broadleaf-forest"], M["bog"]], np.uint8)
        self.assertEqual(sources.combine(out, proposed, "refine", fine).tolist(),
                         [M["pasture"], M["inland-water"], M["broadleaf-forest"], M["bog"]])


    def test_an_osm_orchard_of_berries_takes_back_a_corine_orchard_and_nothing_else(self):
        fine = sources.refinements(GROUND["material"]["refines"], M)
        osm = next(entry for entry in GROUND["material"]["sources"]
                   if entry.get("protocol") == "osm" and [{"landuse": "orchard"}, "orchard"] in entry["legend"]["classes"])
        berries = sources.Legend(osm["legend"], M)({"landuse": "orchard", "trees": "blueberry_plants"})
        out = np.array([M["orchard"], M["forest"], M["grassland"]], np.uint8)
        self.assertEqual(sources.combine(out, np.full(3, berries, np.uint8), "refine", fine).tolist(),
                         [M["arable"], M["forest"], M["grassland"]])

    def test_a_mappers_rock_outranks_the_plants_of_every_map_where_no_look_sees_plants_but_not_water_farmland_or_a_maps_own_rock(self):
        def read_osm(path, legends, bounds, cliffs):
            return [lambda tile, legend=legend: np.full(8, legend({"natural": "bare_rock"}), np.uint8) for legend in legends], []

        with tempfile.TemporaryDirectory() as work, mock.patch.object(sources.tempfile, "mkdtemp", return_value=work), \
                mock.patch.object(sources, "read_osm", side_effect=read_osm):
            steps = sources.chain("material", GROUND, VOCABULARY, {}.get, [-9, 37, -8, 38], "osm.pbf")
        cover = np.array([M[k] for k in ("needleleaf-forest", "scrub", "inland-water", "arable", "scree", "built-up", "broadleaf-forest",
                                         "needleleaf-forest")], np.uint8)
        # Summer sees grey ground at NDVI 0.1, but a dark canopy at 0.8 on the seventh texel. Winter sees the
        # last texel black, in terrain shadow, where the NDVI code is 255.
        summer = np.array([[150, 150, 150, 141]] * 6 + [[40, 55, 38, 230], [150, 150, 150, 141]], np.uint8)
        winter = np.array([[150, 150, 150, 141]] * 7 + [[0, 0, 0, 255]], np.uint8)
        quarters = {1: winter, 3: summer}
        most = np.max([q[..., 3] for q in quarters.values()], axis=0)
        for step in steps:
            cover = step(cover, sources.Tile(tiles.transform(13, 0, 0), 10, quarters, most, None))
        self.assertEqual(cover.tolist(), [M[k] for k in ("bare-rock", "bare-rock", "inland-water", "arable", "scree", "built-up", "broadleaf-forest",
                                                          "bare-rock")])

    def test_the_osm_file_gives_the_named_areas_and_the_cliffs_that_meet_the_box(self):
        import osmium

        nodes = {1: (7.0, 45.0), 2: (7.01, 45.0), 3: (7.01, 45.01), 4: (7.0, 45.01),
                 5: (9.0, 45.0), 6: (9.01, 45.0), 7: (9.01, 45.01), 8: (9.0, 45.01)}
        ways = {10: ([1, 2, 3, 4, 1], {"natural": "scree"}), 11: ([5, 6, 7, 8, 5], {"natural": "scree"}),
                12: ([1, 3], {"natural": "cliff", "height": "12 m"}), 13: ([5, 7], {"natural": "cliff"}),
                14: ([2, 4], {"highway": "path"})}
        legend = sources.Legend({"match": "tags", "classes": [[{"natural": "scree"}, "scree"]]}, M)
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "osm"
            with osmium.SimpleWriter(osmium.io.File(str(path), "pbf")) as writer:
                for id, location in nodes.items():
                    writer.add_node(osmium.osm.mutable.Node(id=id, location=location))
                for id, (refs, tags) in ways.items():
                    writer.add_way(osmium.osm.mutable.Way(id=id, nodes=refs, tags=tags))
            (scree,), cliffs = sources.read_osm(path, [legend], [6.9, 44.9, 7.1, 45.1], True)
        self.assertEqual(scree.codes, [M["scree"]])
        self.assertEqual([height for _, height in cliffs], [12.0])
        self.assertAlmostEqual(shapely.bounds(cliffs[0][0])[0], float(sources.mercator_m(7.0, 45.0)[0]), places=3)

    def test_the_steep_ground_on_either_side_of_a_cliff_line_is_rock_and_the_gentle_and_far_ground_keeps_its_cover(self):
        entry = next(entry for entry in GROUND["material"]["sources"] if entry.get("rule") == "cliff-face")
        z, x, y = 13, 3900, 3170
        t, texel = tiles.transform(z, x, y), tiles.texel_m(z, y)
        # A cliff line along the middle of row 256 over the west three quarters, and one 6 m high along row 100;
        # the ground falls south at 45°, and at 11° from column 300 on.
        row_y = t.f + t.e * 256.5
        line = shapely.linestrings([(t.c, row_y), (t.c + t.a * 384, row_y)])
        low_y = t.f + t.e * 100.5
        low = shapely.linestrings([(t.c + t.a * 50, low_y), (t.c + t.a * 250, low_y)])
        rows = np.arange(tiles.TILE, dtype=np.float32)[:, None] * texel
        heights = -np.where(np.arange(tiles.TILE)[None, :] < 300, rows, 0.2 * rows)
        cover = np.full((tiles.TILE, tiles.TILE), M["broadleaf-forest"], np.uint8)
        cover[256, 10], cover[256, 20] = M["inland-water"], M["arable"]
        cliffs = [(line, None), (low, 6.0)]
        out = sources.CliffFace(entry, VOCABULARY, cliffs)(cover, sources.Tile(t, texel, None, None, None, lambda: heights))
        reach = int(entry["reach_m"] / texel)
        at = {(256 - reach, 100): "bare-rock", (256, 100): "bare-rock", (256 + reach, 100): "bare-rock",
              (256 + reach + 2, 100): "broadleaf-forest", (256, 350): "broadleaf-forest",
              (256, 10): "inland-water", (256, 20): "arable", (100, 100): "bare-rock", (101, 100): "broadleaf-forest"}
        self.assertEqual({k: int(out[k]) for k in at}, {k: M[name] for k, name in at.items()})

    def test_the_finest_survey_that_names_a_class_refines_the_cover(self):
        surveys = {
            "losmasser-no-regional": [130, 130, 130, 130, 130, 130],
            "losmasser-no-local": [None, 307, 308, 308, 307, 308],
            "losmasser-no-detailed": [None, None, 130, 310, 308, 140],
        }

        def units(files, entry, bounds, legend, path):
            return lambda tile: np.array([legend(value) for value in files], np.uint8)

        with tempfile.TemporaryDirectory() as work, mock.patch.object(sources.tempfile, "mkdtemp", return_value=work), \
                mock.patch.object(sources, "Units", side_effect=units):
            steps = sources.chain("material", GROUND, VOCABULARY, surveys.get, [4, 57, 32, 72])
        cover = np.array([M["sparse"]] * 4 + [M["forest"], M["sparse"]], np.uint8)
        for step in steps:
            cover = step(cover, None)
        self.assertEqual(cover.tolist(), [M[k] for k in ("bare-rock", "scree", "bare-rock", "sparse", "forest", "sparse")])


    def test_slovak_corine_replaces_the_old_edition_before_parcel_refinement(self):
        surveys = {"corine-land-cover": ["312", "222", "221", "231", "222"],
                   "land-cover-sk": [311, 211, 221, 231, None],
                   "lpis-sk": [None, None, "ovocný sad", "trvalý trávny porast", None]}

        def pixels(files, legend):
            return lambda tile: np.array([0 if v is None else legend(v) for v in files], np.uint8)

        with tempfile.TemporaryDirectory() as work, mock.patch.object(sources.tempfile, "mkdtemp", return_value=work), \
                mock.patch.object(sources, "Raster", side_effect=lambda e, f, l, *args: pixels(f, l)), \
                mock.patch.object(sources, "Units", side_effect=lambda f, e, b, l, p: pixels(f, l)):
            steps = sources.chain("material", GROUND, VOCABULARY, surveys.get, [16.8, 47.7, 22.6, 49.7])
        cover = np.array([M[k] for k in ("forest", "arable", "arable", "grassland", "arable")], np.uint8)
        for step in steps:
            cover = step(cover, None)
        self.assertEqual(cover.tolist(), [M[k] for k in ("broadleaf-forest", "arable", "orchard", "pasture", "orchard")])

    def test_active_croatian_parcels_mask_older_crops_but_keep_rock_in_karst_pasture(self):
        surveys = {"cadastre-hr": [105, 103, 107, 602, 105, 602, 602],
                   "land-cover-hr": [None, "222", "332", "321", "223", None, None],
                   "arkod-hr": [411.0, 421.0, 321.0, 321.0, None, None, None]}

        def units(files, entry, bounds, legend, path):
            return lambda tile: np.array([0 if v is None else legend(v) for v in files], np.uint8)

        with tempfile.TemporaryDirectory() as work, mock.patch.object(sources.tempfile, "mkdtemp", return_value=work), \
                mock.patch.object(sources, "Units", side_effect=units):
            steps = sources.chain("material", GROUND, VOCABULARY, surveys.get, [15, 44, 16, 45])
        cover = np.array([M[name] for name in ("arable", "arable", "sparse", "grassland", "arable", "sparse", "forest")], np.uint8)
        for step in steps:
            cover = step(cover, None)
        self.assertEqual(cover.tolist(), [M[k] for k in ("arable", "olive-grove", "bare-rock", "pasture", "olive-grove", "bare-rock", "forest")])


class HeathTest(unittest.TestCase):
    def test_ground_that_greens_in_spring_is_heath_only_off_calcareous_rock(self):
        entry = next(entry for entry in GROUND["material"]["sources"] if entry.get("rule") == "satellite-heath")
        # Summer as red as green with an NDVI of 0.6; spring green. Texels: on limestone, on granite, on
        # limestone where spring saw snow, and scrub on granite.
        summer, spring = (150, 150, 120, 204), (100, 140, 80, 204)
        quarters = {q: np.array([[spring if q == 2 else summer] * 4], np.uint8) for q in range(1, 5)}
        quarters[2][0, 2, 3] = 1
        most = np.full((1, 4), 204, np.uint8)
        rock = np.array([[L["limestone"], L["granite"], L["limestone"], L["granite"]]], np.uint8)
        out = np.array([[M["grassland"], M["grassland"], M["grassland"], M["forest"]]], np.uint8)
        heath = sources.Heath(entry, VOCABULARY)(out, sources.Tile(None, None, quarters, most, rock))
        self.assertEqual(heath.tolist(), [[M["grassland"], M["heath"], M["heath"], M["forest"]]])


class LithologyTest(unittest.TestCase):
    def test_pyrenean_rock_and_deposit_polygons_stop_at_the_country_border(self):
        bounds = [1.4, 42.44, 1.75, 42.62]
        # One formation spans the window. A lake deposit covers its southern half.
        with tempfile.TemporaryDirectory() as work, mock.patch.object(sources.tempfile, "mkdtemp", return_value=work):
            files = {}
            for name, field, code, north in [("geology", "CODE_LEG", 63, 42.62), ("quaternary", "CODE_MAP", 20, 42.52)]:
                path = Path(work) / f"{name}.geojson"
                geom = shapely.box(bounds[0], bounds[1], bounds[2], north)
                pyogrio.raw.write(path, geometry=shapely.to_wkb([geom]), fields=[field], field_data=[np.array([code])],
                                  geometry_type="Polygon", crs="EPSG:4326", driver="GeoJSON")
                files[f"pyrenees-{name}-ad"] = {path.name: path}
            steps = sources.chain("lithology", GROUND, VOCABULARY, files.get, bounds)
            for lon, lat, expected in [(1.55, 42.55, "granite"), (1.55, 42.49, "unknown"), (1.73, 42.49, "limestone")]:
                x, y = geo.mercator(lon, lat, 12)
                tile = sources.Tile(tiles.transform(12, int(x), int(y)), None, None, None, None)
                rock = np.full((tiles.TILE, tiles.TILE), L["limestone"], np.uint8)
                for step in steps:
                    rock = step(rock, tile)
                self.assertEqual(rock[int(y % 1 * tiles.TILE), int(x % 1 * tiles.TILE)], L[expected])

    def test_estonian_sheets_supersede_overview_deposits_even_at_a_bedrock_exposure(self):
        maps = {
            "egt-bedrock-ee-200k": {"indeks": [2250300] * 5},
            "egt-deposits-ee-200k": {"lito200": [40, 40, 80, 80, 40], "genees200": [100, 10, 40, 40, 10]},
            "egt-deposits-ee-50k": {"litoloogia": [None, None, 20000, 290, 300], "stratigr": [None, None, 120, 140, 260]},
        }

        def units(fields, entry, bounds, legend, path):
            return lambda tile: np.array([legend(v) for v in fields[entry["field"]]], np.uint8)

        with tempfile.TemporaryDirectory() as work, mock.patch.object(sources.tempfile, "mkdtemp", return_value=work), \
                mock.patch.object(sources, "Units", side_effect=units):
            for layer, base, expected in [
                ("lithology", "granite", ["unknown", "alluvium-colluvium", "dolomite", "unknown", "marl-clay"]),
                ("material", "sparse", ["sand", "sand", "sparse", "sparse", "sparse"]),
            ]:
                codes = getattr(VOCABULARY, layer)
                out = np.full(5, codes[base], np.uint8)
                for step in sources.chain(layer, GROUND, VOCABULARY, maps.get, [24, 59, 25, 60]):
                    out = step(out, None)
                self.assertEqual(out.tolist(), [codes[k] for k in expected])

    def test_polish_till_masks_buried_rock_and_an_unmapped_sheet_keeps_the_fallback(self):
        maps = {"smgp-pl": ["Gliny zwalowe na wapieniach", "Granity", None, "Wapienie", "Wapienie"],
                "mlp-pl": [None, None, None, 10230, 10120],
                "smgt-pl": [None, None, None, None, "Dolomity ławicowe, ciemne"]}

        def units(values, entry, bounds, legend, path):
            return lambda tile: np.array([legend(value) for value in values], np.uint8)

        with tempfile.TemporaryDirectory() as work, mock.patch.object(sources.tempfile, "mkdtemp", return_value=work), \
                mock.patch.object(sources, "Units", side_effect=units):
            steps = sources.chain("lithology", GROUND, VOCABULARY, maps.get, [19, 49, 20, 50])
        rock = np.full(5, L["sandstone"], np.uint8)
        for step in steps:
            rock = step(rock, None)
        self.assertEqual(rock.tolist(), [0, L["granite"], L["sandstone"], L["chalk"], L["dolomite"]])

    def test_czech_bedrock_requires_the_national_rock_at_the_surface(self):
        z, x, y = 12, *map(int, geo.mercator(14.813, 50.561, 12))
        bounds = geo.tile_bounds(z, x, y)
        west, south, east, north = bounds
        quarter = (east - west) / 4
        polygons = [shapely.box(west + i * quarter, south, west + (i + 1) * quarter, north) for i in range(4)]
        legend = sources.Legend({"match": "code", "classes": [["112", "sandstone"], ["110", "marl-clay"]]}, L)
        bedrock = lambda tile: np.full((tiles.TILE, tiles.TILE), L["sandstone"], np.uint8)
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "egdi.gpkg"
            pyogrio.raw.write(path, layer="GeologicUnitView", driver="GPKG", crs="EPSG:4326", geometry_type="Polygon",
                              geometry=shapely.to_wkb(polygons), fields=["geolunitid", "country"],
                              field_data=[np.array(["GU112", "GU426", "GU110", "GU112"]),
                                          np.array(["CZ-CGS", "CZ-CGS", "CZ-CGS", "other"])])
            both = sources.CzechBedrock(bedrock, {path.name: path}, bounds, legend, Path(tmp) / "surface.gpkg")
            rock = both(sources.Tile(tiles.transform(z, x, y), tiles.texel_m(z, y), None, None, None))
        centres = np.arange(4) * tiles.TILE // 4 + tiles.TILE // 8
        self.assertEqual(rock[tiles.TILE // 2, centres].tolist(), [L["sandstone"], 0, 0, 0])

    def test_ispra_only_replaces_the_coarser_map_when_named_constituents_agree(self):
        from tools.trailview.italy import ispra_units

        groups = {"same": ["granitoid", "granite"], "mixed": ["granite", "basalt"], "unknown": ["granite", "Unknown"]}
        units = []
        for name, rocks in groups.items():
            parts = "".join(f'<ge:composition><ge:CompositionPart><ge:material xlink:href="http://example.org/{rock}"/>'
                            '</ge:CompositionPart></ge:composition>' for rock in rocks)
            units.append(f'<gml:featureMember><ge:GeologicUnit gml:id="{name}">{parts}</ge:GeologicUnit></gml:featureMember>')
        with tempfile.TemporaryDirectory() as tmp:
            archive = Path(tmp) / "survey"
            with zipfile.ZipFile(archive, "w") as z:
                z.writestr("italy.gml", '<gml:FeatureCollection xmlns:gml="http://www.opengis.net/gml/3.2" '
                           'xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:ge="http://inspire.ec.europa.eu/schemas/ge-core/4.0">'
                           + "".join(units) + '</gml:FeatureCollection>')
            row = next(r for r in GROUND["lithology"]["sources"] if r["source"] == "geology-it-100k")
            _, codes = ispra_units(archive, sources.Legend(row["legend"], L))
            self.assertEqual(codes, {"#same": L["granite"]})

    def test_egdi_names_the_rock_over_igme_5000_and_its_chalk_refines_limestone_within_its_reach(self):
        z, x, y = 10, *map(int, geo.mercator(8.40, 46.82, 10))
        bounds = geo.tile_bounds(z, x, y)
        west, south, east, north = bounds
        km = 1 / (111.32 * math.cos(math.radians((south + north) / 2)))
        igme = next(entry for entry in GROUND["lithology"]["sources"] if entry["source"] == "igme5000")
        egdi = next(entry for entry in GROUND["lithology"]["sources"] if entry["source"] == "egdi-geology")
        with tempfile.TemporaryDirectory() as tmp, mock.patch.object(tempfile, "tempdir", tmp):
            root = Path(tmp)
            # IGME 5000, in its zip as the store holds it: limestone everywhere.
            x0, y0, x1, y1 = Transformer.from_crs("EPSG:4326", "EPSG:3034", always_xy=True).transform_bounds(west - 1, south - 1, east + 1, north + 1)
            (root / "shp").mkdir()
            pyogrio.raw.write(root / "shp" / f"{igme['layer']}.shp", geometry=shapely.to_wkb([shapely.box(x0, y0, x1, y1)]),
                              field_data=[np.array(["carbonates, consolidated"], object)], fields=[igme["field"]], crs="EPSG:3034",
                              geometry_type="Polygon", driver="ESRI Shapefile")
            archive = root / "33e6f843"
            with zipfile.ZipFile(archive, "w") as z_:
                for path in sorted((root / "shp").iterdir()):
                    z_.write(path, f"europe/data/{path.name}")
            # EGDI: chalk over the west 10 km of the tile, and a cover unit east of it.
            uri = "http://inspire.ec.europa.eu/codelist/LithologyValue/"
            gpkg = root / "a1b2c3"
            pyogrio.raw.write(gpkg, geometry=shapely.to_wkb([shapely.box(west - 1, south - 1, west + 10 * km, north + 1),
                                                             shapely.box(west + 10 * km, south - 1, east + 1, north + 1)]),
                              field_data=[np.array([uri + "chalk", uri + "clayWithFlints"], object)], fields=[egdi["field"]],
                              crs="EPSG:4326", geometry_type="Polygon", driver="GPKG", layer=egdi["layer"])
            files = {"igme5000": {"IGME5000.zip": archive}, "egdi-geology": {"GeologicUnitView.gpkg": gpkg}}
            steps = sources.chain("lithology", GROUND, VOCABULARY, files.get, bounds)
            from tools.trailview import ground

            rock = ground.Lithology(steps)(z, x, y)
            kept = sorted(path.name for path in root.iterdir() if not path.name.startswith("ground-"))
            self.assertEqual(kept, ["33e6f843", "a1b2c3", "shp"], "the zip is read in place, the units kept in the scratch")
        column = lambda lon: int((lon - west) / (east - west) * tiles.TILE)
        self.assertEqual(rock[256, column(west + 5 * km)], L["chalk"])
        self.assertEqual(rock[256, column(west + 11 * km)], L["chalk"], "IGME 5000's limestone 1 km from EGDI's chalk")
        self.assertEqual(rock[256, column(west + 15 * km)], L["limestone"], "5 km from EGDI's chalk")


def playing(service):
    """The services of a capture played by `service(params)`, the query and form of a request, which
    gives a body or raises; no wait between tries."""
    def open_url(request, timeout=60):
        params = dict(urllib.parse.parse_qsl(urllib.parse.urlsplit(request.full_url).query))
        return io.BytesIO(service(params | dict(urllib.parse.parse_qsl((request.data or b"").decode()))))
    return mock.patch("tools.planner_runtime.open_url", open_url), mock.patch.object(sources.time, "sleep")


class CaptureTest(unittest.TestCase):
    """A captured answer of each national map through its capture and the units of its source; and the
    capture's batches, pages, retries and resume against a service that a test plays."""

    def units(self, source, bounds, out):
        entry = sources.entry_of(source, GROUND)
        layer = M if any(entry is e for e in GROUND["material"]["sources"]) else L
        # The store takes no hidden file of a capture.
        files = {p.name: p for p in out.iterdir() if not p.name.startswith(".")}
        units = sources.Units(files, entry, bounds, sources.Legend(entry["legend"], layer), out.parent / "units.gpkg")
        return sorted(units.within((-2e7, -2e7, 2e7, 2e7))[1].tolist())

    def archived(self, source, bounds, answer, answered, unnamed, crs, name, driver):
        """The codes and pages of the capture of the bounds from the zip that the archive keeps: the
        features of a service's `answer`, whose class is in the field `answered`, after one that the
        legend does not name, and before one outside the bounds; two features to a page. A second
        capture reads the unpacked copy without the zip."""
        entry, features = sources.entry_of(source, GROUND), json.loads((CAPTURED / source / answer).read_text())["features"]
        values = [feature["properties"][answered] for feature in features]
        west, south, east, north = bounds
        geometries = [shapely.box(*bounds), *(shapely.geometry.shape(f["geometry"]) for f in features),
                      shapely.box(east + 0.01, south, east + 0.02, north)]
        to_map = Transformer.from_crs("EPSG:4326", crs, always_xy=True)
        projected = shapely.transform(np.array(geometries), lambda xy: np.stack(to_map.transform(xy[:, 0], xy[:, 1]), axis=-1))
        # No reserve: a test's temporary disk can have less than 4 GiB free.
        with tempfile.TemporaryDirectory() as tmp, mock.patch.object(sources, "ARCHIVE_PAGE", 2), mock.patch.object(sources, "RESERVE", 0):
            tmp = Path(tmp)
            pyogrio.raw.write(str(tmp / name), geometry=shapely.to_wkb(projected), field_data=[np.array([unnamed, *values, values[0]], object)],
                              fields=[entry["field"]], layer=entry["layer"], driver=driver, geometry_type="MultiPolygon",
                              promote_to_multi=True, crs=crs)
            with zipfile.ZipFile(tmp / "map.zip", "w", zipfile.ZIP_DEFLATED) as z:
                z.writestr("metadata.html", "")
                for path in sorted((tmp / name).rglob("*")) if (tmp / name).is_dir() else [tmp / name]:
                    z.write(path, path.relative_to(tmp))
            out = tmp / "out"
            out.mkdir()
            (out / "features-00009.geojson").write_text("{}")
            capture = lambda: sources.fetch(source, bounds, out, 13, GROUND, archive=tmp / "map.zip", work=tmp / "work")
            pages = lambda: [[f["properties"] for f in json.loads(page.read_text())["features"]] for page in sorted(out.glob("features-*"))]
            capture()
            self.assertEqual(pages(), [[{entry["field"]: value} for value in values[i:i + 2]] for i in range(0, len(values), 2)],
                             "in id order, without the feature that the legend does not name, the one outside or the old page")
            first = pages()
            (tmp / "map.zip").unlink()
            capture()
            self.assertEqual(pages(), first, "a later capture reads the unpacked copy without the zip")
            return self.units(source, bounds, out)

    def test_the_units_of_a_zipped_geopackage_are_read_from_a_copy_that_does_not_stay(self):
        entry, bounds = next(e for e in GROUND["material"]["sources"] if e["source"] == "sigpac-es"), (-0.6, 38.4, -0.5, 38.5)
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            pyogrio.raw.write(str(tmp / "recinto.gpkg"), geometry=shapely.to_wkb(np.array([shapely.box(*bounds)])), field_data=[np.array(["OV"], object)],
                              fields=[entry["field"]], layer=entry["layer"], driver="GPKG", geometry_type="Polygon", crs="EPSG:4326")
            # The store names a part by its digest, without an extension.
            with zipfile.ZipFile(tmp / "0a1b", "w", zipfile.ZIP_DEFLATED) as z:
                z.write(tmp / "recinto.gpkg", "03_ALICANTE/recinto.gpkg")
            (tmp / "recinto.gpkg").unlink()
            out = tmp / "out"
            out.mkdir()
            with mock.patch.object(pyogrio.raw, "read", wraps=pyogrio.raw.read) as read:
                units = sources.Units({"03_ALICANTE_rec_2026_20251215_gpkg.zip": tmp / "0a1b"}, entry, bounds, sources.Legend(entry["legend"], M), out / "units.gpkg")
            self.assertEqual(units.within((-2e7, -2e7, 2e7, 2e7))[1].tolist(), [M["olive-grove"]])
            self.assertFalse(any("/vsizip/" in str(call.args[0]) for call in read.call_args_list), "SQLite never reads through the zip")
            self.assertEqual([p.name for p in out.iterdir()], ["units.gpkg"])

    def test_ireland_names_exposed_rock_and_wet_grassland(self):
        codes = self.archived("land-cover-ie", [-9.744, 51.998, -9.742, 51.999], "features.geojson", "LEVEL_2_VALUE",
                              "Buildings", "EPSG:2157", "map.gdb", "OpenFileGDB")
        self.assertEqual(codes, sorted([M["bare-rock"], M["bare-rock"], M["wet-grassland"]]))

    def test_scotland_names_dry_and_wet_heath(self):
        codes = self.archived("land-cover-gb-sct", [-3.230, 57.021, -3.226, 57.024], "page.json", "HABITAT_CODE", "J1",
                              "EPSG:27700", "map.gpkg", "GPKG")
        self.assertEqual(codes, [M["heath"], M["heath"]])

    def test_grpk_captures_polygons_from_each_numbered_shapefile(self):
        bounds = [23, 55, 23.01, 55.01]
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for layer, code in [("PLOTAI_1", "sd42"), ("PLOTAI_2", "hd6"), ("PLOTAI_L", "sd42")]:
                pyogrio.raw.write(root / f"{layer}.shp", geometry=shapely.to_wkb([shapely.box(*bounds)]),
                                  fields=["GKODAS"], field_data=[np.array([code], object)], geometry_type="Polygon",
                                  crs="EPSG:4326", driver="ESRI Shapefile")
            archive = root / "GRPK.zip"
            with zipfile.ZipFile(archive, "w") as z:
                for part in root.iterdir():
                    if part != archive:
                        z.write(part, f"GRPK_Open_SHP/{part.name}")
            out = root / "capture"
            sources.fetch("grpk-lt", bounds, out, 15, archive=archive, work=root / "copy")
            classes = [f["properties"]["GKODAS"] for page in out.glob("features-*.geojson")
                       for f in json.loads(page.read_bytes())["features"]]
            self.assertCountEqual(classes, ["sd42", "hd6"])

    def test_an_arcgis_capture_filters_by_the_legend_retries_asks_again_past_the_transfer_limit_and_resumes(self):
        import http.client
        from urllib.error import HTTPError

        entry, asked, calls = sources.entry_of("geology-it", GROUND), [], []

        def service(params):
            calls.append(params)
            if len(calls) == 1:
                raise HTTPError("https://arcgis.example.org", 502, "Bad Gateway", {}, None)
            if len(calls) == 3:
                return b'{"error": {"code": 500, "message": "busy"}}'
            if len(calls) == 4:
                raise http.client.IncompleteRead(b"{")
            if "returnIdsOnly" in params:
                self.assertIn("LITHO1 = 'calcare'", params["where"])
                # 999 is gone before the capture asks for it.
                return json.dumps({"objectIdFieldName": "OBJECTID", "objectIds": [*range(450, 0, -1), 999]}).encode()
            ids = [int(i) for i in params["objectIds"].split(",")]
            asked.append(ids)
            return json.dumps({"type": "FeatureCollection", "features": [
                {"type": "Feature", "geometry": None, "properties": {"OBJECTID": i, "LITHO1": "calcare"}}
                for i in ids[:150] if i != 999]}).encode()

        network, wait = playing(service)
        serial = mock.patch.object(sources, "ThreadPoolExecutor", lambda n: Serial())
        with tempfile.TemporaryDirectory() as tmp, network, wait, serial, mock.patch.object(sources, "VANISHED", 0.01):
            out = Path(tmp)
            (out / "features-00001.geojson").write_text('{"type": "FeatureCollection", "features": []}')
            sources.fetch_features("https://arcgis.example.org/0", entry, [-9.8, 51.9, -9.6, 52.1], out, 1e-5,
                                   sources.Legend(entry["legend"], L))
            pages = {path.name: [f["properties"]["OBJECTID"] for f in json.loads(path.read_text())["features"]]
                     for path in sorted(out.glob("features-*"))}
        self.assertEqual(pages["features-00000.geojson"], list(range(1, 201)), "asked again for the ids past the limit of 150")
        self.assertEqual(pages["features-00001.geojson"], [], "the page that a failed run kept stays")
        self.assertEqual(pages["features-00002.geojson"], list(range(401, 451)), "without the vanished id")
        self.assertEqual([ids[0] for ids in asked], [1, 151, 401, 999], "the kept page is not asked again")

    def test_an_arcgis_batch_that_the_service_cannot_write_as_geojson_comes_as_esri_json(self):
        def service(params):
            if "returnIdsOnly" in params:
                return json.dumps({"objectIdFieldName": "OBJECTID", "objectIds": [7]}).encode()
            if params["f"] == "geojson":
                return b'{"error": {"code": 400, "message": "Failed to execute query."}}'
            # A clockwise square of 4 with a counter-clockwise hole of 1.
            # A self-crossing ring, as thinning can make one, is kept as what it bounds.
            rings = [[[0, 0], [0, 2], [2, 2], [2, 0], [0, 0]], [[0.5, 0.5], [1, 0.5], [1, 1], [0.5, 1], [0.5, 0.5]],
                     [[3, 0], [3, 2], [4, 0], [4, 1], [3, 0]]]
            return json.dumps({"features": [{"attributes": {"OBJECTID": 7, "LITHO1": "calcare"}, "geometry": {"rings": rings}}]}).encode()

        import shapely.geometry

        entry = sources.entry_of("geology-it", GROUND)
        network, wait = playing(service)
        with tempfile.TemporaryDirectory() as tmp, network, wait:
            sources.fetch_features("https://arcgis.example.org/0", entry, [0, 0, 2, 2], Path(tmp), 1e-5,
                                   sources.Legend(entry["legend"], L))
            feature, = json.loads((Path(tmp) / "features-00000.geojson").read_text())["features"]
        self.assertEqual(feature["properties"], {"OBJECTID": 7, "LITHO1": "calcare"})
        self.assertAlmostEqual(shapely.geometry.shape(feature["geometry"]).area, 3.75 + 5 / 6)

    def test_an_arcgis_error_with_a_4xx_code_fails_at_once(self):
        calls = []

        def service(params):
            calls.append(params)
            return b'{"error": {"code": 400, "message": "Invalid where"}}'

        entry = sources.entry_of("geology-it", GROUND)
        network, wait = playing(service)
        with tempfile.TemporaryDirectory() as tmp, network, wait, self.assertRaises(sources.Refused):
            sources.fetch_features("https://arcgis.example.org/0", entry, [-9.8, 51.9, -9.6, 52.1], Path(tmp), 1e-5,
                                   sources.Legend(entry["legend"], L))
        self.assertEqual(len(calls), 1)

    def test_a_resumed_capture_drops_its_pages_when_their_positions_mean_other_features(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            sources.positions(out, "ids a")
            (out / "features-00000.geojson").write_text("{}")
            sources.positions(out, "ids a")
            self.assertTrue((out / "features-00000.geojson").exists())
            sources.positions(out, "ids b")
            self.assertFalse((out / "features-00000.geojson").exists())


class UnpackTest(unittest.TestCase):
    """The copy of an archived zip: a stopped unpack resumes, and it refuses a full disk and a zip of
    other files."""

    def zip(self, tmp, members):
        with zipfile.ZipFile(tmp / "map.zip", "w", zipfile.ZIP_DEFLATED) as z:
            for name, body in members.items():
                z.writestr(name, body)
        return tmp / "map.zip"

    def test_a_stopped_unpack_resumes_with_the_members_in_place_after_a_check_of_the_free_space(self):
        Usage = collections.namedtuple("Usage", "total used free")
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            archive = self.zip(tmp, {"map.gdb/a": b"aaaa", "map.gdb/b": b"bbbbbb", "readme.html": b""})
            work = tmp / "copy"
            (work / "map.gdb").mkdir(parents=True)
            (work / "map.gdb/a").write_bytes(b"xxxx")
            (work / "map.gdb/b.part").write_bytes(b"bb")
            free = lambda bytes: mock.patch("shutil.disk_usage", return_value=Usage(0, 0, sources.RESERVE + bytes))
            with free(5):
                self.assertRaisesRegex(RuntimeError, "needs 0.0 GiB more", sources.unpack, archive, work)
            with free(7):
                self.assertEqual(sources.unpack(archive, work), str(work / "map.gdb"), "only the missing 6 bytes count")
            self.assertEqual((work / "map.gdb/a").read_bytes(), b"xxxx", "a member in place stays")
            self.assertEqual((work / "map.gdb/b").read_bytes(), b"bbbbbb")
            self.assertTrue((work / ".complete").is_file())
            self.assertFalse((work / "readme.html").exists())
            (work / ".complete").unlink()
            with mock.patch("shutil.disk_usage", return_value=Usage(0, 0, 0)):
                sources.unpack(archive, work)
            self.assertTrue((work / ".complete").is_file(), "a copy that lacks only `.complete` needs no space")

    def test_a_zip_without_one_geopackage_or_filegdb_is_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            archive = self.zip(Path(tmp), {"a.gpkg": b"a", "b.gpkg": b"b"})
            self.assertRaisesRegex(ValueError, "not one GeoPackage or FileGDB", sources.unpack, archive, Path(tmp) / "copy")

    def test_selects_the_requested_language_of_a_geopackage(self):
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp) / "copy"
            archive = self.zip(Path(tmp), {r"maps\fr\map.gpkg": b"fr", r"maps\de\map.gpkg": b"de"})
            path = Path(sources.unpack(archive, work, "maps/de/map.gpkg"))
            self.assertEqual(path, work / "map.gpkg")
            self.assertEqual(path.read_bytes(), b"de")


class Serial:
    """A pool that runs each call in turn, so a played service sees one order."""

    def __enter__(self):
        return self

    def __exit__(self, *_):
        return False

    def map(self, function, items):
        return map(function, items)


if __name__ == "__main__":
    unittest.main()
