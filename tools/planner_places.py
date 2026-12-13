"""Build rider-place tiles from the same POI database that serves search."""

import argparse
import gzip
import itertools
import json
import math
import sqlite3
import sys
from contextlib import closing
from pathlib import Path

from . import planner_mvt as mvt, step_request

KINDS = Path(__file__).resolve().parents[1] / "planner/search/place-kinds.json"
# The only zoom: a route corridor reads few tiles, and rider places keep each tile small.
ZOOM = 11


def rider_kinds():
    """The rider-place kinds included in the archive."""
    return {kind for kinds in json.loads(KINDS.read_text()).values() for kind in kinds}


def tile(places):
    """A vector tile with one `pois` layer of (id, properties, x, y) points."""
    layer = mvt.Layer("pois")
    for identity, properties, x, y in places:
        layer.add(identity, properties, mvt.POINT, [9, mvt.zigzag(x), mvt.zigzag(y)])
    return layer.encode()


def position(lon, lat):
    """The point in units of zoom-11 tiles."""
    return ((lon + 180) / 360 * (1 << ZOOM),
            (1 - math.asinh(math.tan(math.radians(lat))) / math.pi) / 2 * (1 << ZOOM))


def point(source, kind, name, lon, lat, ele):
    """(id, properties, x, y) of a place in its tile."""
    if source[0] not in 'nwrQ' or not source[1:].isdigit() or not 0 < int(source[1:]) < 2**44:
        raise ValueError('A place has no representable source identity')
    x, y = position(lon, lat)
    properties = {'kind': kind, 'name': name, 'lon': str(lon), 'lat': str(lat)}
    if ele is not None:
        properties['ele'] = round(ele)
    return (('nwrQ'.index(source[0]) + 1) * 2**44 + int(source[1:]), properties,
            math.floor((x % 1) * mvt.EXTENT), math.floor((y % 1) * mvt.EXTENT))


def derive(database, destination):
    from pmtiles.tile import Compression, TileType, zxy_to_tileid
    from pmtiles.writer import write

    def tile_id(lon, lat):
        return zxy_to_tileid(ZOOM, *map(math.floor, position(lon, lat)))

    kinds = rider_kinds()
    count = tiles = 0
    with closing(sqlite3.connect(database.resolve().as_uri() + '?mode=ro', uri=True)) as db:
        meta = {key: json.loads(value) for key, value in db.execute('SELECT key,value FROM metadata')}
        if meta.get('component') != 'pois':
            raise ValueError('Place tiles require the POI search component')
        bounds = meta['bounds']
        # Past its cache SQLite sorts in files in TMPDIR, so the step holds one tile of places.
        db.execute('PRAGMA temp_store=FILE')
        db.create_function('tile_id', 2, tile_id)
        rows = db.execute(f'SELECT tile_id(lon,lat) AS tile,source,kind,name,lon,lat,ele FROM places '
            f'WHERE kind IN ({",".join("?" * len(kinds))}) AND lon BETWEEN ? AND ? AND lat BETWEEN ? AND ? '
            'ORDER BY tile,source', (*kinds, bounds[0], bounds[2], bounds[1], bounds[3]))
        with write(destination) as writer:
            for key, group in itertools.groupby(rows, key=lambda row: row[0]):
                points = [point(*row[1:]) for row in group]
                writer.write_tile(key, gzip.compress(tile(points), mtime=0))
                count += len(points)
                tiles += 1
            # PMTiles needs a directory entry even when the region has no rider places.
            if not tiles:
                writer.write_tile(tile_id(bounds[0], bounds[1]), gzip.compress(tile([]), mtime=0))
                tiles = 1
            writer.finalize({'tile_type': TileType.MVT, 'tile_compression': Compression.GZIP,
                'min_zoom': ZOOM, 'max_zoom': ZOOM, 'center_zoom': ZOOM,
                'min_lon_e7': round(bounds[0]*1e7), 'min_lat_e7': round(bounds[1]*1e7),
                'max_lon_e7': round(bounds[2]*1e7), 'max_lat_e7': round(bounds[3]*1e7),
                'center_lon_e7': round((bounds[0]+bounds[2])*5e6), 'center_lat_e7': round((bounds[1]+bounds[3])*5e6)}, {
                'name': 'OpenBikeComputer rider places', 'attribution': meta['attribution'], 'osm_sha256': meta['osm_sha256'],
                'vector_layers': [{'id': 'pois', 'minzoom': ZOOM, 'maxzoom': ZOOM,
                    'fields': {'kind': 'String', 'name': 'String', 'lon': 'String', 'lat': 'String', 'ele': 'Number'}}]})
    return {'places': count, 'tiles': tiles}


def step():
    """The `obc data` step `planner/places`: `places.pmtiles` from the database of `planner/search/pois`."""
    request = step_request.read()
    (database,) = request["layers"]["planner/search/pois"].values()
    step_request.metrics(request, derive(Path(database), Path(request["output"]) / "places.pmtiles"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("database", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    print(derive(args.database, args.output))


if __name__ == "__main__":
    step() if sys.argv[1:] == ["--step"] else main()
