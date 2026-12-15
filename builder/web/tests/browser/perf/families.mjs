// The resource family of a delivered request: the unit of the report and of a deliberate delay.
import { extname } from 'node:path';

const RELEASE = /^\/releases\/[0-9a-f]{64}/;
const SITE_FILES = { '.html': 'document', '': 'document', '.js': 'script', '.css': 'style', '.wasm': 'wasm', '.woff2': 'font' };
const API = [['/v1/route', 'route'], ['/v1/region', 'region'], ['/reverse', 'reverse'], ['/query', 'query']];
const OBJECTS = [['/planner/catalog.json', 'catalogue'], ['/route-pictures/', 'pictures'], ['/home-views/', 'home-views'], ['/cell-catalog/', 'device-catalog']];

/** The family of an entry of the origin log. The hosts are the ones of the planner catalogue. */
export function family({ host, path, source }) {
  const file = path.split('?')[0];
  if (source === 'site') return SITE_FILES[extname(file)] ?? 'asset';
  if (host === 'tiles.openbikecomputer.com') {
    const [first, second, third] = file.replace(RELEASE, '').split('/').slice(1);
    if (first === 'maps') return third === 'fonts' ? 'glyphs' : 'sprites';
    // The catalogue of signposted routes: its cells, and its files of facts, long trails and trail lists.
    if (first === 'routes') return { facts: 'facts', long: 'trail', trails: 'trails' }[third] ?? 'routes';
    return first.replace(/\.json$/, '') || second;
  }
  if (host === 'releases.openbikecomputer.com') return API.find(([end]) => file.endsWith(end))?.[1] ?? 'api';
  if (host === 'maps.openbikecomputer.com') return OBJECTS.find(([start]) => file.startsWith(start))?.[1] ?? 'objects';
  return `other:${host}`;
}

/** `z/x/y` of a request for one tile by its address, else null: a range of a pack names no tile on the wire. */
export const tile = ({ path }) => path.split('?')[0].match(/\/(\d+\/\d+\/\d+)(\.\w+)?$/)?.[1] ?? null;
