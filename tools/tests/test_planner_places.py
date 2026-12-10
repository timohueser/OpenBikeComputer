"""Place tiles keep the identities, names, coordinates and heights of searchable rider places."""

import gzip
import json
from pathlib import Path
import sqlite3
import tempfile
import unittest

from tools import planner_mvt as mvt, planner_places as places


def pois(tile):
    """(id, properties) of each feature of the tile's `pois` layer."""
    for _, layer in mvt.fields(tile):
        parts = list(mvt.fields(layer))
        if dict(parts).get(1) != b"pois":
            continue
        keys = [value.decode() for field, value in parts if field == 3]
        values = [next(v.decode() if number == 1 else v for number, v in mvt.fields(value) if number in (1, 5))
                  for field, value in parts if field == 4]
        for feature in (value for field, value in parts if field == 2):
            fields = dict(mvt.fields(feature))
            tags = mvt.packed(fields.get(2, b""))
            yield fields.get(1), {keys[k]: values[v] for k, v in zip(tags[::2], tags[1::2])}


class PlacesArchive(unittest.TestCase):
    def test_tiles_are_a_projection_of_the_search_database(self):
        from pmtiles.reader import MmapSource, all_tiles, Reader
        with tempfile.TemporaryDirectory() as directory:
            source, target = Path(directory) / 'pois.sqlite', Path(directory) / 'places.pmtiles'
            with sqlite3.connect(source) as db:
                db.executescript('CREATE TABLE metadata(key,value); CREATE TABLE places(source,kind,name,lon,lat,ele);')
                db.executemany('INSERT INTO metadata VALUES (?,?)', [(k,json.dumps(v)) for k,v in {
                    'component':'pois', 'bounds':[7,47,9,49], 'osm_sha256':'a'*64, 'attribution':'OSM'}.items()])
                db.executemany('INSERT INTO places VALUES (?,?,?,?,?,?)', [
                    ('n1','campsite','Camp',7.9,47.9,None), ('w2','parking','Car park',7.9,47.9,None),
                    ('r3','drinking_water','Water',7.900001,47.900001,None), ('n4','hotel','Outside',10,50,None),
                    ('Q5','pass','Curated pass',7.900002,47.900002,2106.4), ('Q7','pass','Col',8.5,48.5,1000),
                    ('r8','drinking_water','Spring',7.1,48.9,None), ('n6','campsite','Upper camp',7.1,48.9,None)])
            self.assertEqual(places.derive(source,target), {'places':6,'tiles':3})
            with target.open('rb') as stream:
                data=MmapSource(stream)
                self.assertEqual(Reader(data).metadata()['osm_sha256'],'a'*64)
                self.assertTrue(Reader(data).header()['clustered'])
                tiles=list(all_tiles(data))
            # Tiles in tile-ID order, places in source order within a tile, though the two orders differ.
            self.assertEqual([(zxy, [r[0] for r in pois(gzip.decompress(tile))]) for zxy, tile in tiles], [
                ((11,1064,704), [2**44+6,3*2**44+8]), ((11,1068,712), [4*2**44+5,2**44+1,3*2**44+3]),
                ((11,1072,707), [4*2**44+7])])
            records=list(pois(gzip.decompress(tiles[1][1])))
            self.assertEqual([r[1] for r in records], [
                {'kind':'pass','name':'Curated pass','lon':'7.900002','lat':'47.900002','ele':2106},
                {'kind':'campsite','name':'Camp','lon':'7.9','lat':'47.9'},
                {'kind':'drinking_water','name':'Water','lon':'7.900001','lat':'47.900001'}])
            with sqlite3.connect(source) as db:
                db.execute('DELETE FROM places')
            empty = Path(directory) / 'empty.pmtiles'
            self.assertEqual(places.derive(source, empty), {'places': 0, 'tiles': 1})
            with empty.open('rb') as stream:
                self.assertEqual(list(pois(gzip.decompress(list(all_tiles(MmapSource(stream)))[0][1]))), [])
            with sqlite3.connect(source) as db:
                db.execute("UPDATE metadata SET value='\"addresses\"' WHERE key='component'")
            with self.assertRaisesRegex(ValueError,'POI search component'):
                places.derive(source,Path(directory)/'invalid.pmtiles')


if __name__ == '__main__':
    unittest.main()
