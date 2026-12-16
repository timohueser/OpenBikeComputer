"""Verify stored planner grid artifacts without preparing data or runtimes."""

import argparse
import base64
from contextlib import contextmanager, nullcontext
import gzip
from itertools import accumulate
import json
from pathlib import Path
import struct
import subprocess

from . import (planner_grid_index as index, planner_grid_maps as grid_maps, planner_grid_offline as grid_offline,
               planner_offline as offline, planner_runtime as runtime)
from .planner_grid_search import search_metadata
from .planner_map_archive import pixels


GEOMETRIES = ('point', 'line', 'area')


# The bit of `level` in a vertex word of the feature tiles, over the widening.
LEVEL_BIT = 1 << 20


def features(data):
    """The features of a TrailView feature tile (specs/trailview-features.md): `kind`, `tags`, `geometry` and
    `parts`. A part has `outer`, `xy` and, when the feature has heights, `z` in metres with None where a height is
    not solved, and the codes `along`, `tangent`, `grade`, `bank`, `widen`, `side`, `walk` and `level` of its alignment when
    it has one. A path with a landed end also has the two endpoint flags."""
    position = 0

    def read():
        nonlocal position
        value = shift = 0
        while True:
            byte = data[position]
            position += 1
            value |= (byte & 0x7F) << shift
            shift += 7
            if byte < 0x80:
                return value

    signed = lambda value: value >> 1 ^ -(value & 1)
    strings = []
    for _ in range(read()):
        length = read()
        strings.append(bytes(data[position:position + length]).decode())
        position += length
    heads = [(strings[read()], read()) for _ in range(read())]
    decoded = []
    for kind, header in heads:
        tags = {}
        for _ in range(read()):
            key = strings[read()]
            tags[key] = strings[read()]
        decoded.append({'kind': kind, 'tags': tags, 'geometry': GEOMETRIES[header & 3], 'parts': []})
    counts = []
    for feature, (_, header) in zip(decoded, heads):
        sizes = []
        for _ in range(header >> 4):
            count = read()
            sizes.append(count >> 1)
            feature['parts'].append({'outer': bool(count & 1), 'xy': [], **({'z': []} if header & 4 else {})})
        counts.append(sizes)
    for feature, sizes, (_, header) in zip(decoded, counts, heads):
        x, y, height = 0, 0, 0
        for part, size in zip(feature['parts'], sizes):
            for _ in range(size):
                x, y = x + signed(read()), y + signed(read())
                part['xy'].append([x, y])
                if header & 4:
                    code = read()
                    height += signed(code - 1) if code else 0
                    part['z'].append(height / 100 if code else None)
    aligned = []
    for feature, sizes, (_, header) in zip(decoded, counts, heads):
        for part, size in zip(feature['parts'], sizes):
            along = read() if header & 8 else 0
            if along:
                part['along'] = along - 1
                aligned.append((part, size))
    column = lambda: [[read() for _ in range(size)] for _, size in aligned]
    tangents, grades, banks, words = column(), column(), column(), column()
    for (part, _), tangent, grade, bank, word in zip(aligned, tangents, grades, banks, words):
        part['tangent'] = [turn % 1024 for turn in accumulate(map(signed, tangent))]
        part['grade'] = list(accumulate(map(signed, grade)))
        part['bank'] = [signed(value) for value in bank]
        part['widen'] = [(value & (LEVEL_BIT - 1)) >> 4 for value in word]
        part['side'] = [value & 3 for value in word]
        part['walk'] = [value >> 2 & 3 for value in word]
        part['level'] = [value >> 20 & 1 for value in word]
        if word and (word[0] | word[-1]) & (1 << 21):
            part['landed'] = [word[0] >> 21 & 1, word[-1] >> 21 & 1]
    if position != len(data):
        raise ValueError('A feature tile has bytes after its last feature')
    return decoded


@contextmanager
def vector_reader():
    try:
        process = subprocess.Popen(['node', str(Path(__file__).with_name('planner_mvt_verify.mjs'))],
                                   stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    except OSError as error:
        raise ValueError('Prepare Node and the locked builder reader before MVT verification') from error
    try:
        if process.stdout.readline().strip() != 'ready':
            raise ValueError(process.stderr.read().strip() or 'Prepared MVT reader failed')
        def read(data, kind):
            process.stdin.write(json.dumps([kind, base64.b64encode(data).decode()]) + '\n')
            process.stdin.flush()
            if process.stdout.readline().strip() != 'ok':
                raise ValueError(process.stderr.read().strip() or 'Prepared MVT reader failed')
        yield read
    finally:
        process.stdin.close()
        process.stdout.close()
        process.stderr.close()
        process.wait()


def size(data):
    return struct.unpack('<II', pixels(data)[:8])


def images(data):
    """The images of a tile body, one after the other. A WebP image is 8 + the RIFF size in its bytes 4 to 7 long;
    an image of another format takes the rest of the body."""
    found = []
    while data:
        end = 8 + int.from_bytes(data[4:8], 'little') if data[:4] == b'RIFF' else len(data)
        found.append(data[:end])
        data = data[end:]
    return found


def archive(path, kind, vector=None):
    from pmtiles.reader import Reader, MmapSource, all_tiles
    from pmtiles.tile import Compression, TileType

    with path.open('rb') as stream:
        read = MmapSource(stream)
        reader = Reader(read)
        header, metadata = reader.header(), reader.metadata()
        index.check_pack_format(kind, metadata)
        colour = kind.startswith('trailview-colour-q')
        expected = (TileType.UNKNOWN if kind in {'snow-seasons', 'climate', 'trailview-features', 'trailview-stamps'} or colour
                    else TileType.WEBP if kind in {'terrain', 'shade', 'snow', 'snow-levels'} or kind.startswith('trailview-')
                    else TileType.MVT)
        if header['tile_type'] != expected:
            raise ValueError(f'Unexpected {kind} tile format')
        if kind in runtime.RELIEF:
            compression = Compression.NONE if kind == 'shade' else Compression.GZIP
            if header['tile_compression'] != compression or not 10 <= header['min_zoom'] <= header['max_zoom'] <= 12:
                raise ValueError('Unexpected relief zoom or compression')
        if expected == TileType.MVT and vector is None:
            with vector_reader() as vector:
                return archive(path, kind, vector)
        # The compression and the zooms of the snow archives: specs/planner-snow-tiles.md.
        if kind in {'snow', 'snow-levels'} and header['tile_compression'] != Compression.NONE:
            raise ValueError(f'Unexpected {kind} tile compression')
        zooms = {'snow': (0, 11), 'snow-levels': (0, 11), 'snow-seasons': (2, 14)}.get(kind)
        if zooms and not zooms[0] <= header['min_zoom'] <= header['max_zoom'] <= zooms[1]:
            raise ValueError(f'Unexpected {kind} zoom')
        count = 0
        for (z, _x, _y), data in all_tiles(read):
            if not header['min_zoom'] <= z <= header['max_zoom'] or not data:
                raise ValueError('Invalid tile or zoom')
            if header['tile_compression'] == Compression.GZIP:
                data = gzip.decompress(data)
            elif header['tile_compression'] != Compression.NONE:
                raise ValueError('Unsupported tile compression')
            if kind == 'shade' and size(data) != (384, 384):
                raise ValueError('Shade tile size differs')
            if kind in {'snow', 'snow-levels'}:
                # One run image, or four: specs/planner-snow-tiles.md.
                if [size(image) for image in images(data)] != [(512, 512)] * (1 if kind == 'snow' else 4):
                    raise ValueError('Snow tile size differs')
            elif expected == TileType.MVT:
                vector(data, kind)
            elif kind == 'trailview-features':
                features(data)
            elif kind == 'snow-seasons':
                seasons = metadata.get('seasons')
                if type(seasons) is not int or seasons <= 0 or len(data) != 2 * seasons * 64 * 64:
                    raise ValueError('Snow tile size differs')
            elif colour:
                # The NDVI tile, then the colour: specs/trailview-tiles.md#colour.
                if [size(image) for image in images(data)] != [(256, 256), (512, 512)]:
                    raise ValueError('Colour tile size differs')
            elif kind == 'climate':
                # The two fixed layouts of specs/planner-climate-tiles.md.
                sizes = {8: 24 * 16 * (2 + 2 * 12 + 12 * 16 + 5 * 52),
                         9: 12 * 8 * (2 + 2 * 12 + 5 * 10 * 52)}
                if len(data) != sizes.get(z):
                    raise ValueError('Climate tile size differs')
            count += 1
        if not count or count != header['addressed_tiles_count']:
            raise ValueError('Archive tile count differs')


def verify(source):
    document = json.loads((source / 'release.json').read_bytes())
    indexes, named = {}, {}
    for step in document['indexes']:
        data = (source / 'indexes' / step / 'index.json').read_bytes()
        step_index = json.loads(data)
        if step_index['kind'] in indexes:
            raise ValueError('Duplicate grid index')
        indexes[step_index['kind']], named[step] = step_index, index.described(data, step_index)
        # The folder of the step: its block indexes, and each plain file with its decoded bytes.
        folder = source / 'named' / step
        blocks = runtime.block_indexes(step_index['files'])
        plain = {name: entry for name, entry in step_index['files'].items() if runtime.plain(name)}
        if {path.relative_to(folder).as_posix() for path in folder.rglob('*') if path.is_file()} != blocks.keys() | plain.keys():
            raise ValueError(f'The named files of {step} differ from its grid index')
        if any((folder / name).read_bytes() != data for name, data in blocks.items()):
            raise ValueError(f'A block index of {step} differs from its grid index')
        for name, entry in plain.items():
            offline.verify(folder / name, entry)
    found = {path.parent.relative_to(source / 'indexes').as_posix() for path in (source / 'indexes').rglob('index.json')}
    if found != named.keys():
        raise ValueError('The planner descriptor does not name each grid index')
    options = {key: document[key] for key in index.RELEASE_OPTIONS}
    files, release, cells = index.compose(indexes, options)
    if document != index.document(release, named):
        raise ValueError('Planner descriptor differs from its grid indexes')
    previous = json.loads((source / 'previous.json').read_bytes())['files'] if (source / 'previous.json').exists() else None
    changed = lambda name: previous is None or previous.get(name) != files[name]
    selected = {name: entry for name, entry in files.items() if changed(name) or name.endswith('.json')}
    if any(name.startswith('maps/tiles/') and name.endswith('.pmtiles') and entry['bytes'] > grid_maps.PACK_BYTES
           for name, entry in files.items()):
        raise ValueError(f'A map pack is larger than {grid_maps.PACK_BYTES} bytes')
    output = source / 'runtime'
    offline.materialize(source, output, {'files': selected}, ('',))
    catalog, offline_cells = grid_offline.compose({kind: item for kind, item in indexes.items() if kind != 'offline'}, options)
    documents = {'offline/catalog.json': catalog, **{f'offline/cells/{name}.json': cell for name, cell in offline_cells.items()}}
    if (set(indexes['offline']['files']) != documents.keys()
            or any(json.loads((output / name).read_bytes()) != item for name, item in documents.items())):
        raise ValueError('Offline catalog differs from its grid indexes')
    # An unchanged directory is not in `runtime/`; the release that changed it checked its bytes.
    directory = output / 'routing/directory.bin'
    if changed('routing/directory.bin') and runtime.digest(directory) != document['routing_package']:
        raise ValueError('Routing package differs from the planner descriptor')
    # The two whole search databases of the server and the cells of a phone.
    databases = [(f"search/{component}/{document['region']}.sqlite", document['bounds']) for component in ('pois', 'addresses')]
    databases += [(name, cell['bounds']) for cell in cells for name in cell['files'] if name.startswith('search/')]
    for name, bounds in databases:
        if not changed(name): continue
        metadata = search_metadata(output / name, full=True)
        if (metadata['component'] != Path(name).parts[-2] or metadata['bounds'] != bounds
                or metadata['osm_sha256'] != document['osm_sha256']
                or metadata['time_zone'] != indexes['pois']['metadata']['time_zone']):
            raise ValueError('Search database source, component or coverage differs')
    needs_vector = any(name.endswith('.pmtiles') and changed(name) and Path(name).parts[2] in {'basemap', 'places', 'overlays', 'contours'} for name in files)
    with vector_reader() if needs_vector else nullcontext() as vector:
        for name in files:
            if name.startswith('maps/') and name.endswith('.json') and Path(name).stem in index.MAP_KINDS:
                kind = Path(name).stem
                if json.loads((output / name).read_bytes()) != indexes[kind]['metadata']:
                    raise ValueError('Map metadata differs from its grid index')
            if name.endswith('.pmtiles') and changed(name):
                archive(output / name, Path(name).parts[2], vector)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source', type=Path)
    verify(parser.parse_args().source)


if __name__ == '__main__':
    main()
