import { createHash } from 'node:crypto';
import { gzipSync } from 'node:zlib';
import { pack, range } from '../../../test-support/planner/pack.ts';

const objects = new Map(), blocks = new Map(), levels = new Map();
const hash = key => createHash('sha256').update(key).digest('hex');

/** Recover the logical name for assertions and substitutions in individual journeys. */
export const logical = url => objects.get(url.pathname)?.name ?? url.pathname;

// The fixture writes bodies in input order. Only body ranges correspond to a zoom.
export function tileZoom(request) {
  const offset = Number(request.headers().range?.slice(6).split('-')[0]);
  return levels.get(logical(new URL(request.url())))?.get(offset);
}

/** The fixture serves indexes and immutable object ranges on one origin. */
export function grid(request, headers, tile) {
  const { pathname } = new URL(request.url());
  const object = objects.get(pathname);
  if (object?.get) {
    const part = range(object.get(tile), request.headers().range);
    return { ...part, headers: { ...headers, ...part.headers } };
  }
  if (blocks.has(pathname)) return { headers, json: blocks.get(pathname) };
  const cell = /^\/routes\/tiles\/(hiking|bicycle|mtb|trails|facts)\/([35])-(\d+)-(\d+)\.json$/.exec(pathname);
  const map = /^\/tiles\/([a-z-]+)\/([057])-(\d+)-(\d+)\.json$/.exec(pathname);
  if (!cell && !map) return;
  const [, kind, b, bx, by] = cell ?? map;
  const block = {};
  const add = (file, name, get) => {
    const sha256 = hash(name);
    block[file] = { sha256, encoding: 'identity' };
    objects.set('/objects/' + sha256, { name, get });
  };
  if (cell) {
    for (let x = bx * 16; x < bx * 16 + 16; x++) for (let y = by * 16; y < by * 16 + 16; y++) {
      const file = `${+b + 4}-${x}-${y}.json`;
      add(file, `/routes/tiles/${kind}/${file}`);
    }
  } else {
    const z = +b ? +b + 2 : 0, size = +b ? 4 : 1;
    for (let x = bx * size; x < bx * size + size; x++) for (let y = by * size; y < by * size + size; y++) {
      const name = `${z}-${x}-${y}.pmtiles`;
      const archives = new Map();
      const path = `/${kind}/${name}`;
      add(name, path, tile => {
        if (archives.has(tile)) return archives.get(tile);
        const tiles = [], end = z === 0 ? 6 : z === 7 ? 8 : 14;
        for (let level = z; level <= end; level++) {
          const n = 2 ** (level - z);
          for (let dx = 0; dx < n; dx++) for (let dy = 0; dy < n; dy++) {
            const tx = x * n + dx, ty = y * n + dy;
            const data = tile(kind, level, tx, ty);
            if (data) tiles.push({ z: level, x: tx, y: ty, data: kind === 'contours' ? gzipSync(data) : data });
          }
        }
        const archive = pack(tiles, {}, kind === 'contours');
        if (kind === 'shade' || kind === 'contours' || kind === 'terrain') {
          const index = new Map();
          let offset = archive.length - tiles.reduce((size, t) => size + t.data.length, 0);
          for (const t of tiles) { index.set(offset, t.z); offset += t.data.length; }
          levels.set(path, index);
        }
        archives.set(tile, archive);
        return archive;
      });
    }
  }
  blocks.set(pathname, block);
  return { headers, json: block };
}
