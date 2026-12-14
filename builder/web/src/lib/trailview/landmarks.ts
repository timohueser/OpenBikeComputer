import { classifyRings, VectorTile } from '@mapbox/vector-tile';
import { PbfReader } from 'pbf';
import { openArchive, type Tiles } from '../planner/layers/archive';
import { worldPixel } from '../planner/layers/mercator';
import { placeTile } from '../planner/place-index';
import { insideRings, ringsBox } from './terrain/bins';
import type { landmarkView } from './landmark-view';

export type Landmark = { name: string; lon: number; lat: number; kind: 'summit' | 'pass' | 'lake' | 'city' | 'town' | 'village'; ele?: number; population?: number };
type Scene = Awaited<ReturnType<typeof landmarkView>>;
type Sample = NonNullable<ReturnType<Scene['surface']>>;
type Area = { id?: number; box: number[]; rings: number[][] };
type Tile = { towns: Landmark[]; lakes: Map<number, Landmark>; areas: Area[]; bytes: number };

const ZOOM = 11, SIDE = 2 ** ZOOM, COLS = 72, ROWS = 48;
const STRIDE = COLS + 1; // One empty cell separates runs on successive rows.
const key = (x: number, y: number) => Math.floor(y) * SIDE + Math.floor(x);
const contains = ({ box, rings }: Area, x: number, y: number) =>
    x >= box[0] && y >= box[1] && x <= box[2] && y <= box[3] && insideRings(rings, x, y);

function decode(body: Uint8Array<ArrayBuffer>, _: unknown, z: number, x: number, y: number): Tile {
    const { places, water } = new VectorTile(new PbfReader(body)).layers;
    const towns: Landmark[] = [], areas: Area[] = [], lakes = new Map<number, Landmark>();
    let bytes = 128;
    for (const layer of [z === ZOOM && places, water]) {
        if (!layer) continue;
        for (let i = 0; i < layer.length; i++) {
            const feature = layer.feature(i);
            const { name, kind, kind_detail: detail, population } = feature.properties;
            const lake = kind === 'lake' || (kind === 'water' && (!detail || detail === 'lake' || detail === 'reservoir'));
            // Merged basemap polygons lose the last digit that identifies the OSM element type.
            const id = feature.id && Math.floor(feature.id / 10);
            if (feature.type === 3 && lake) {
                const clipped: Area[] = [];
                for (const polygon of classifyRings(feature.loadGeometry())) {
                    const rings = polygon.map(ring => {
                        const out: number[] = [];
                        for (const p of ring) out.push(x + p.x / layer.extent, y + p.y / layer.extent);
                        return out;
                    });
                    const box = ringsBox(rings);
                    const area: Area = { rings, box };
                    if (feature.id && feature.id % 10) area.id = id;
                    else if (box[0] <= x || box[1] <= y || box[2] >= x + 1 || box[3] >= y + 1) clipped.push(area);
                    areas.push(area);
                    for (const ring of rings) bytes += 128 + ring.length * 8;
                }
                if (clipped.length === 1) clipped[0].id = id;
                continue;
            }
            if (feature.type !== 1 || typeof name !== 'string' || !name) continue;
            const type = lake ? 'lake' : kind === 'locality' ? detail : undefined;
            if (type !== 'city' && type !== 'town' && type !== 'village' && type !== 'lake') continue;
            const { geometry } = feature.toGeoJSON(x, y, z);
            if (geometry.type !== 'Point') continue;
            const [lon, lat] = geometry.coordinates;
            if (type === 'lake' && id) lakes.set(id, { name, kind: type, lon, lat });
            else if (type !== 'lake') towns.push({ name, kind: type, lon, lat, population: Number(population ?? 0) });
            bytes += 128;
        }
    }
    // One tile feature can group unrelated lakes. Match each complete outline to its own point.
    for (const [id, lake] of lakes) {
        const [u, v] = worldPixel([lake.lon, lake.lat], 2 ** z);
        const area = areas.find(a => contains(a, u, v));
        if (area) area.id = id;
    }
    return { towns, lakes, areas, bytes };
}

/** Centre the text in a broad, uninterrupted patch of visible water. The frame counts as shoreline. */
export function lakeCentre(cells: Set<number>, columns: number, margin: number) {
    if (cells.size < 4) return;
    const stride = columns + 1;
    let cx = 0, cy = 0;
    for (const i of cells) { cx += i % stride; cy += Math.floor(i / stride); }
    cx /= cells.size;
    cy /= cells.size;
    let best: number | undefined, score = -Infinity;
    for (const i of cells) {
        const x = i % stride, y = Math.floor(i / stride);
        if (x < margin || x >= columns - margin) continue;
        let w = 1, h = 1;
        while (cells.has(i - w) && cells.has(i + w)) w++;
        while (cells.has(i - h * stride) && cells.has(i + h * stride)) h++;
        if (w === 1 && (x === margin || x === columns - margin - 1)) continue;
        const value = Math.min(w, 2 * h) + 0.25 * (w + h) - 0.2 * Math.hypot(x - cx, y - cy);
        if (value > score) { best = i; score = value; }
    }
    return best;
}

async function lakeCentres(samples: Map<number, Sample>, tiles: Map<number, Tile>, base: Tiles<Tile>, { width, height, waterAt }: Scene) {
    const lakes = new Map<number, Landmark>(), water = new Map<number, Set<number>>();
    const detail = new Map<string, { z: number; x: number; y: number; cells: number[] }>();
    function mark(id: number, i: number) {
        if (!water.has(id)) water.set(id, new Set());
        water.get(id)!.add(i);
    }
    for (const tile of tiles.values()) for (const [id, p] of tile.lakes) lakes.set(id, p);
    for (const [i, p] of samples) {
        if (p.above < 150 || p.distance < 800 || p.y < 16 || p.y > height - 16) continue;
        const [x, y] = worldPixel(p.at, SIDE);
        const area = tiles.get(key(x, y))?.areas.find(a => contains(a, x, y));
        if (area?.id && lakes.has(area.id)) { mark(area.id, i); continue; }
        // Smaller lakes get their names at higher zooms. Close up, even the outline can be absent.
        if (!area && (p.distance > 3500 || !waterAt(p.at))) continue;
        const z = p.distance < 5500 ? 14 : p.distance < 12000 ? 13 : 12;
        const [u, v] = worldPixel(p.at, 2 ** z).map(Math.floor);
        const id = [z, u, v].join('/');
        if (!detail.has(id)) detail.set(id, { z, x: u, y: v, cells: [] });
        detail.get(id)!.cells.push(i);
    }
    const wanted = [...detail.values()].sort((a, b) => b.cells.length - a.cells.length).slice(0, 8);
    await Promise.all(wanted.map(async ({ z, x, y, cells }) => {
        const tile = await base.tile(z, x, y).catch(() => null);
        if (!tile) return;
        for (const [key, p] of tile.lakes) lakes.set(key, p);
        for (const i of cells) {
            const [u, v] = worldPixel(samples.get(i)!.at, 2 ** z);
            const area = tile.areas.find(a => contains(a, u, v));
            if (area?.id) mark(area.id, i);
        }
    }));
    const centres = new Map<Landmark, Sample>();
    // Put the biggest visible lakes first when two names would overlap.
    for (const [id, cells] of [...water].sort((a, b) => b[1].size - a[1].size)) {
        const lake = lakes.get(id);
        if (!lake) continue;
        const margin = Math.ceil((lake.name.length * 5 + 10) * COLS / width - 0.5);
        const i = lakeCentre(cells, COLS, margin);
        if (i !== undefined) centres.set(lake, samples.get(i)!);
    }
    return centres;
}

/** Spend the tile budget where the terrain is visible, even when the skyline is far from the eye. */
export async function nearby(view: Scene, peaks?: string, lowlands?: string) {
    const { width, height, surface } = view;
    const samples = new Map<number, Sample>(), counts = new Map<number, number>();
    for (let i = 0; i < COLS; i++) for (let j = 0; j < ROWS; j++) {
        const p = surface((i + 0.5) * width / COLS, (j + 0.5) * height / ROWS);
        if (!p) continue;
        const id = key(...worldPixel(p.at, SIDE));
        counts.set(id, (counts.get(id) ?? 0) + 1);
        samples.set(j * STRIDE + i, p);
    }
    const ids = [...counts.keys()].sort((a, b) => counts.get(b)! - counts.get(a)!);
    if (!ids.length) return;
    const unique = new Map<string, Landmark>(), tiles = new Map<number, Tile>();
    async function lowlandNames(url: string) {
        const base = await openArchive(url, { meta: () => null, decode, budgetBytes: 4 * 2 ** 20, bytes: t => t.bytes });
        await Promise.all(ids.slice(0, 12).map(async id => {
            const tile = await base.tile(ZOOM, id % SIDE, Math.floor(id / SIDE)).catch(() => null);
            if (!tile) return;
            tiles.set(id, tile);
            for (const p of tile.towns) unique.set([p.name, p.lon, p.lat].join(), p);
        }));
        return lakeCentres(samples, tiles, base, view);
    }
    const [centres, mountains] = await Promise.all([
        lowlands ? lowlandNames(lowlands).catch(() => new Map<Landmark, Sample>()) : new Map<Landmark, Sample>(),
        peaks ? Promise.all(ids.slice(0, 32).map(id => placeTile(peaks, [ZOOM, id % SIDE, Math.floor(id / SIDE)].join('/')).catch(() => []))) : [],
    ]);
    const places = [...unique.values()];
    for (const tile of mountains) for (const p of tile) {
        if (p.name && (p.kind === 'summit' || p.kind === 'pass')) places.push({ ...p, kind: p.kind, name: p.name });
    }
    return { places, centres };
}
