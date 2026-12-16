import { zxyToTileId } from 'pmtiles';

type Tile = { z: number; x: number; y: number; data: Uint8Array };
type Entry = { id: number; length: number; offset: number };

function directory(entries: Entry[], run: number) {
    const bytes: number[] = [];
    function write(n: number) {
        while (n >= 128) { bytes.push((n % 128) | 128); n = Math.floor(n / 128); }
        bytes.push(n);
    }
    write(entries.length);
    entries.forEach(({ id }, i) => write(id - (entries[i - 1]?.id ?? 0)));
    entries.forEach(() => write(run));
    entries.forEach(({ length }) => write(length));
    entries.forEach(({ offset }) => write(offset + 1));
    return Buffer.from(bytes);
}

/** A PMTiles v3 archive for local fixtures. Tile bodies keep their stored compression. */
export function pack(tiles: Iterable<Tile>, metadata = {}, gzip = false) {
    const bodies = Array.from(tiles);
    const head = prefix(bodies.map(({ z, x, y, data }) => ({ z, x, y, length: data.length })), metadata, gzip);
    return Buffer.concat([head, ...bodies.map(tile => tile.data)]);
}

/** Only the header and directories are kept in memory when the tile bodies live on disk. */
export function prefix(tiles: Iterable<Omit<Tile, 'data'> & { length: number }>, metadata = {}, gzip = false) {
    const entries: Entry[] = [];
    let size = 0, min = 30, max = 0;
    for (const { z, x, y, length } of tiles) {
        entries.push({ id: zxyToTileId(z, x, y), offset: size, length });
        min = Math.min(min, z);
        max = Math.max(max, z);
        size += length;
    }
    entries.sort((a, b) => a.id - b.id);
    const leaves: Buffer[] = [], pointers: Entry[] = [];
    let offset = 0;
    if (entries.length > 1024) {
        for (let i = 0; i < entries.length; i += 1024) {
            const leaf = directory(entries.slice(i, i + 1024), 1);
            pointers.push({ id: entries[i].id, length: leaf.length, offset });
            leaves.push(leaf);
            offset += leaf.length;
        }
    }
    const root = leaves.length ? directory(pointers, 0) : directory(entries, 1);
    const header = Buffer.alloc(127), json = Buffer.from(JSON.stringify(metadata));
    header.write('PMTiles');
    header[7] = 3;
    const start = header.length + root.length, leaf = start + json.length;
    [127, root.length, start, json.length, leaf, offset, leaf + offset, size, entries.length, entries.length, entries.length]
        .forEach((value, i) => header.writeBigUInt64LE(BigInt(value), 8 + 8 * i));
    header.set([1, gzip ? 2 : 1, 0, Math.min(min, max), max], 97);
    [-180, -85, 180, 85].forEach((n, i) => header.writeInt32LE(n * 1e7, 102 + 4 * i));
    return Buffer.concat([header, root, json, ...leaves]);
}

/** A closed byte range, clipped at EOF just as ServeDir does. */
export function range(body: Buffer, header: string) {
    return readRange(body.length, header, (start, end) => body.subarray(start, end));
}

export function readRange(size: number, header: string, read: (start: number, end: number) => Buffer) {
    const match = /^bytes=(\d+)-(\d+)$/.exec(header);
    if (!match) throw new Error(`Expected byte range, got ${header}`);
    const start = +match[1], end = Math.min(+match[2], size - 1);
    return { status: 206, headers: { 'content-range': `bytes ${start}-${end}/${size}` }, body: read(start, end + 1) };
}
