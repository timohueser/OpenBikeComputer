"""Geometry of Luxembourg's open-land and forest biotope inventories."""

import shapely


def biotope_polygons(source, layer, fids, wkb):
    import pyogrio

    polygons = shapely.from_wkb(wkb, on_invalid="fix")
    missing = shapely.is_missing(polygons)
    if layer == "OBK_F" and missing.any():
        # A two-point hole makes an otherwise intact exterior unreadable by GEOS.
        positions = {int(fids[i]): i for i in missing.nonzero()[0]}
        sql = ("SELECT MakePolygon(ExteriorRing(geometry)) AS geometry, rowid AS id FROM OBK_F "
               f"WHERE rowid IN ({','.join(map(str, positions))}) AND NumInteriorRings(geometry) = 1 "
               "AND NumPoints(InteriorRingN(geometry, 1)) < 4")
        _, _, shells, (ids,) = pyogrio.raw.read(source, sql=sql, sql_dialect="SQLITE")
        polygons[[positions[i] for i in ids]] = shapely.from_wkb(shells)
    invalid = ~shapely.is_valid(polygons)
    polygons[invalid] = shapely.make_valid(polygons[invalid], method="structure", keep_collapsed=False)
    return polygons
