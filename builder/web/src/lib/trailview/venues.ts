import type { Coordinate } from '../planner/geo';
import { worldPixel } from '../planner/layers/mercator';
import { corridorTiles, placeSource, placeTile } from '../planner/place-index';
import type { TilePlace } from '../planner/place-groups';
import { poiKinds } from '../planner/poi-kinds';
import type { TrailView } from './engine';
import { UNITS } from './frame/space';
import { DEEPEST, EXTENT, unitScale, type Feature } from './stream/features';
import { BLOCK, RECORD_WORDS } from './structures/house-records';
import { metresPerUnit } from './terrain/bins';
import { NEAR_M, size } from './terrain/lod';

export type Venue = { name: string; type: string; at: Coordinate; source?: string };
type Site = { place: TilePlace; x: number; y: number; style: number };
type Footprint = { site: Site; records: Uint32Array; f: Float32Array; i: number };
// Bits 12–13 select the roof and trim of a venue in houses.wgsl.
export const VENUE_MASK = 3 << 12;
const styles = new Map(Object.entries({
    hut: 1, hotel: 2, hostel: 2, guest_house: 2, restaurant: 3, cafe: 3,
    supermarket: 0, pharmacy: 0, bakery: 0, bike_shop: 0,
}));
const SIDE = size(14), N = UNITS / SIDE;
const tileId = (x: number, y: number) => Math.floor(y / SIDE) * N + Math.floor(x / SIDE);

function inside({ records, f, i }: Footprint, x: number, y: number, pad: number) {
    const dx = (x - records[i]) * f[i + 6], dy = (records[i + 1] - y) * f[i + 6];
    const c = Math.cos(f[i + 2]), s = Math.sin(f[i + 2]);
    return Math.abs(dx * c + dy * s) <= f[i + 3] / 2 + pad && Math.abs(dy * c - dx * s) <= f[i + 4] / 2 + pad;
}

/** One POI inside the fitted house colours all its pieces. A shared roof favours lodging over dining. */
export function matchHouses(records: Uint32Array, sites: Site[]) {
    const f = new Float32Array(records.buffer, records.byteOffset, records.length);
    const matches: Footprint[] = [];
    // A tile in a town can hold thousands of houses. Only test sites in the house's east-west span.
    sites.sort((a, b) => a.x - b.x);
    for (let i = 0; i < records.length; i += RECORD_WORDS) {
        if ((records[i + 7] & 15) > BLOCK) continue;
        const radius = f[i + 3] / f[i + 6], west = records[i] - radius, east = records[i] + radius;
        let lo = 0, hi = sites.length;
        while (lo < hi) {
            const mid = (lo + hi) >> 1;
            if (sites[mid].x < west) lo = mid + 1;
            else hi = mid;
        }
        for (let k = lo; k < sites.length && sites[k].x <= east; k++) {
            const site = sites[k], { x, y } = site;
            if (Math.abs(y - records[i + 1]) > radius) continue;
            if (!inside({ records, f, i, site }, x, y, 0.6)) continue;
            const seed = records[i + 7] >>> 16;
            let start = i;
            while (start && records[start - 1] >>> 16 === seed) start -= RECORD_WORDS;
            for (let j = start; j < records.length && records[j + 7] >>> 16 === seed; j += RECORD_WORDS) {
                const bits = records[j + 7] & VENUE_MASK;
                if (site.style && (!bits || bits > (site.style << 12))) records[j + 7] = (records[j + 7] & ~VENUE_MASK) | (site.style << 12);
                matches.push({ records, f, i: j, site });
            }
        }
    }
    return matches;
}

const rigs: Record<string, string> = { cable_car: 'Cable car', gondola: 'Gondola', chair_lift: 'Chairlift', mixed_lift: 'Mixed lift' };

export function liftAt(lines: Feature[], x: number, y: number, at: Coordinate): Venue | undefined {
    const unit = metresPerUnit(y) * unitScale(DEEPEST);
    const u = x / unitScale(DEEPEST) % EXTENT, v = y / unitScale(DEEPEST) % EXTENT;
    let best: Venue | undefined, nearest = Infinity;
    for (const { parts, tags } of lines) for (const { xy } of parts) {
        for (let i = 2; i < xy.length; i += 2) {
            const dx = xy[i] - xy[i - 2], dy = xy[i + 1] - xy[i - 1];
            const a = u - xy[i - 2], b = v - xy[i - 1];
            const t = Math.max(0, Math.min(1, (a * dx + b * dy) / (dx * dx + dy * dy || 1)));
            const d = Math.hypot(a - t * dx, b - t * dy) * unit;
            const station = (i === 2 && Math.hypot(a, b) * unit < 13) || (i === xy.length - 2 && Math.hypot(a - dx, b - dy) * unit < 13);
            if (d >= nearest || (!station && d > 5)) continue;
            nearest = d;
            const type = rigs[tags.aerialway] ?? 'Drag lift';
            best = { name: tags.name || type, type: station ? type + ' station' : type, at };
        }
    }
    return best;
}

export function venues(engine: TrailView, url: string) {
    const tiles = engine.venueTiles, painted = new Map<number, { records: Uint32Array; hits: Footprint[] }>();
    let lifts: { x: number; y: number; lines: Promise<Feature[]> } | undefined;

    function clear(keep?: (id: number) => boolean) {
        for (const [id, { hits }] of painted) {
            if (keep?.(id)) continue;
            painted.delete(id);
            if (!hits.some(h => h.site.style)) continue;
            tiles.paint(id % N, Math.floor(id / N), records => {
                if (hits[0].records !== records) return false;
                for (const hit of hits) records[hit.i + 7] &= ~VENUE_MASK;
                return true;
            });
        }
    }

    async function prepare(at: Coordinate, current: () => boolean) {
        const keys = corridorTiles([at], NEAR_M / 1000, 11);
        const groups = await Promise.all(keys.map(key => placeTile(url, key).catch(() => [])));
        if (!current()) return;
        const [cx, cy] = worldPixel(at, UNITS), reach = NEAR_M / metresPerUnit(cy);
        const nearby = (id: number) => Math.abs((id % N + 0.5) * SIDE - cx) <= reach + SIDE / 2
            && Math.abs((Math.floor(id / N) + 0.5) * SIDE - cy) <= reach + SIDE / 2;
        clear(nearby);
        const sites = new Map<number, Site[]>();
        for (const group of groups) for (const place of group) {
            const style = styles.get(place.kind);
            if (style === undefined) continue;
            const [x, y] = worldPixel([place.lon, place.lat], UNITS);
            const id = tileId(x, y);
            if (!nearby(id)) continue;
            if (!sites.has(id)) sites.set(id, []);
            sites.get(id)!.push({ place, x, y, style });
        }
        for (const [id, group] of sites) tiles.paint(id % N, Math.floor(id / N), records => {
            // A tile may have left the house cache and come back while the camera moved.
            if (painted.get(id)?.records === records) return false;
            const hits = matchHouses(records, group);
            painted.set(id, { records, hits });
            return hits.some(h => h.site.style !== 0);
        });
    }

    async function pick(at: Coordinate): Promise<Venue | undefined> {
        const [x, y] = worldPixel(at, UNITS), hits = painted.get(tileId(x, y))?.hits ?? [];
        let best: TilePlace | undefined, nearest = Infinity;
        for (const hit of hits) {
            const d = Math.hypot(hit.site.x - x, hit.site.y - y);
            if (d < nearest && inside(hit, x, y, 1)) { best = hit.site.place; nearest = d; }
        }
        if (best) {
            const type = best.kind === 'hut' ? 'Mountain hut' : poiKinds[best.kind].label;
            return { name: best.name && best.name !== best.kind ? best.name : type, type, at: [best.lon, best.lat], source: placeSource(best.id) };
        }
        const u = Math.floor(x / size(DEEPEST)), v = Math.floor(y / size(DEEPEST));
        if (lifts?.x !== u || lifts.y !== v) lifts = { x: u, y: v, lines: tiles.lifts(u, v) };
        return liftAt(await lifts.lines, x, y, at);
    }
    return { prepare, pick, clear };
}
