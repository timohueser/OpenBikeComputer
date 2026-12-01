// The catalog of the hub: each region of the TrailView ruleset with its countries, spots, pack and
// outline, and each country in scope with its regions. `obc tune catalog` uploads it.

import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

export const ROOT = fileURLToPath(new URL('..', import.meta.url));
/** Degrees between two points of the grid that finds the countries of a region. */
const GRID = 0.1;
/** A country belongs to a region with this many grid points in it, or with half of its own points. */
const MIN_POINTS = 3;
/** The outline of the map keeps a vertex that lies farther than this, in degrees, from the line of its neighbours. */
const OUTLINE = 0.08;
/** The view of a spot that names no date, time or weather: never today's date, so a shot stays comparable. */
export const DEFAULT_VIEW = { date: '2026-07-15', time: '14:00', weather: 'sunny' };

const read = (root, path) => JSON.parse(readFileSync(join(root, path), 'utf8'));
const pretty = id => id.replace(/-/g, ' ').replace(/^./, c => c.toUpperCase());

/**
 * Per grid row, the grid points inside a shape: the rings of the shape cross the row at sorted
 * longitudes, and the points between the first and the second, the third and the fourth are inside.
 */
function rasterize(rings, mark) {
    const edges = rings.flatMap(ring => ring.map((point, i) => [point, ring[(i + 1) % ring.length]]));
    const south = Math.min(...rings.flat().map(p => p[1])), north = Math.max(...rings.flat().map(p => p[1]));
    for (let row = Math.ceil(south / GRID); row <= Math.floor(north / GRID); row++) {
        const lat = row * GRID + 1e-7;
        const crossings = [];
        for (const [[x0, y0], [x1, y1]] of edges) if ((y0 > lat) !== (y1 > lat)) crossings.push(x0 + ((lat - y0) / (y1 - y0)) * (x1 - x0));
        crossings.sort((a, b) => a - b);
        for (let i = 0; i + 1 < crossings.length; i += 2) {
            for (let column = Math.ceil(crossings[i] / GRID); column <= Math.floor(crossings[i + 1] / GRID); column++) mark(`${row},${column}`);
        }
    }
}

/** A ring with only the vertices that shape it (Douglas–Peucker). */
function simplify(ring) {
    // A ring ends where it starts, so it is cut in two at the vertex farthest from its start.
    const keep = new Uint8Array(ring.length), last = ring.length - 1;
    let middle = 0;
    for (let i = 1; i < last; i++) if (Math.hypot(ring[i][0] - ring[0][0], ring[i][1] - ring[0][1]) > Math.hypot(ring[middle][0] - ring[0][0], ring[middle][1] - ring[0][1])) middle = i;
    keep[0] = keep[middle] = keep[last] = 1;
    const stack = [[0, middle], [middle, last]];
    while (stack.length) {
        const [first, last] = stack.pop();
        const [ax, ay] = ring[first], [bx, by] = ring[last], length = Math.hypot(bx - ax, by - ay) || 1;
        let far = 0, at = -1;
        for (let i = first + 1; i < last; i++) {
            const distance = Math.abs((bx - ax) * (ay - ring[i][1]) - (ax - ring[i][0]) * (by - ay)) / length;
            if (distance > far) [far, at] = [distance, i];
        }
        if (far > OUTLINE) {
            keep[at] = 1;
            stack.push([first, at], [at, last]);
        }
    }
    return ring.filter((_, i) => keep[i]).map(([lon, lat]) => [Number(lon.toFixed(2)), Number(lat.toFixed(2))]);
}

/** A pack with the packs that it extends merged in, as `merged` of tools/trailview/rules.py does. */
function merged(root, name) {
    const pack = read(root, `data/trailview/packs/${name}.json`);
    if (!pack.extends) return pack;
    const base = merged(root, pack.extends);
    const out = { ...base, ...pack };
    for (const key of ['trees', 'ground', 'herds']) out[key] = { ...base[key], ...pack[key] };
    return out;
}

/** The species of a pack table. A species with a Latin name that draws another model uses a stand-in. */
export const species = table => Object.entries(table ?? {}).map(([id, entry]) => ({
    name: pretty(id), ...(entry.latin ? { latin: entry.latin } : {}), ...(entry.latin && entry.model && entry.model !== id ? { shown_as: pretty(entry.model) } : {}),
}));

/** The Commons page of a picture address, `…/commons/a/ab/NAME` or its thumbnail `…/commons/thumb/a/ab/NAME/1920px-NAME`. */
export const commonsPage = url => {
    const name = /\/commons\/(?:thumb\/)?[0-9a-f]\/[0-9a-f]{2}\/([^/]+)/.exec(url)?.[1];
    return name && `https://commons.wikimedia.org/wiki/File:${name}`;
};

export function spotsOf(root, region) {
    try {
        return read(root, `tune/spots/${region}.json`);
    } catch (error) {
        if (error.code === 'ENOENT') return [];
        throw error;
    }
}

export function build(root = ROOT) {
    const scope = [...readFileSync(join(root, 'data/regions/europe.toml'), 'utf8').match(/^countries\s*=\s*\[([^\]]*)\]/m)[1].matchAll(/"([A-Z]{2})"/g)].map(m => m[1].toLowerCase());
    const borders = read(root, 'data/trailview/countries.json').countries.filter(c => scope.includes(c.iso));
    const countryAt = new Map(), size = {};
    for (const { iso, rings } of borders) {
        rasterize(rings, point => {
            countryAt.set(point, iso);
            size[iso] = (size[iso] ?? 0) + 1;
        });
    }
    const files = readdirSync(join(root, 'data/trailview/regions'));
    const nameOf = new Intl.DisplayNames(['en'], { type: 'region' });
    const regions = [];
    for (const eco of read(root, 'data/trailview/ecoregions.json').regions) {
        const rules = read(root, `data/trailview/regions/${eco.short}.json`);
        const points = {};
        for (const polygon of eco.polygons) {
            rasterize(polygon, point => {
                const iso = countryAt.get(point);
                if (iso) points[iso] = (points[iso] ?? 0) + 1;
            });
        }
        const countries = Object.keys(points).filter(iso => points[iso] >= MIN_POINTS || points[iso] * 2 >= size[iso]).sort();
        if (!countries.length) continue;
        const pack = merged(root, rules.pack);
        const styles = new Set([...(typeof pack.style === 'string' ? [pack.style] : Object.values(pack.style ?? {})), ...(pack.houses ? [pack.houses] : [])]);
        regions.push({
            id: eco.short, name: eco.name, about: rules.about, km2: eco.km2, countries,
            subregions: files.filter(f => f.startsWith(`${eco.short}.`) && f !== `${eco.short}.json`).map(f => ({ id: f.slice(0, -5), name: read(root, `data/trailview/regions/${f}`).name })),
            spots: spotsOf(root, eco.short).map(s => ({ id: s.id, name: s.name, ...(s.photo ? { photo: { credit: s.photo.credit, page: commonsPage(s.photo.url) } } : {}) })),
            pack: { trees: species(pack.trees), ground: species(pack.ground), herds: species(pack.herds), styles: [...styles].map(pretty) },
            outline: eco.polygons.map(polygon => simplify(polygon[0])).filter(ring => ring.length > 3),
        });
    }
    regions.sort((a, b) => a.name.localeCompare(b.name));
    const countries = scope.filter(iso => regions.some(r => r.countries.includes(iso)))
        .map(iso => ({ id: iso, name: nameOf.of(iso.toUpperCase()), regions: regions.filter(r => r.countries.includes(iso)).map(r => r.id) }))
        .sort((a, b) => a.name.localeCompare(b.name));
    return { regions, countries };
}
