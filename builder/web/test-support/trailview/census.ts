// The water samples of the TrailView fixture, on the CPU, at which census.mjs reads kept_off on the GPU: the
// plants in water. The README's "Shots and flights" says the same in short.
import { readdirSync, readFileSync } from 'node:fs';
import { gunzipSync } from 'node:zlib';
import config from '../../tests/browser/trailview/fixture/config.json' with { type: 'json' };
import { worldPixel } from '../../src/lib/planner/layers/mercator';
import { UNITS } from '../../src/lib/trailview/frame/space';
import { decodeFeatures, DEEPEST, type Feature } from '../../src/lib/trailview/stream/features';
import { features, insideRings, metresPerUnit, RIVER, STREAM } from '../../src/lib/trailview/terrain/bins';
import { size, type Node } from '../../src/lib/trailview/terrain/lod';

export interface FixtureTile { tile: Node; list: Feature[] }

const FEATURES = new URL('../../tests/browser/trailview/fixture/features/', import.meta.url);

/** The feature tiles of the fixture. */
export function fixtureTiles(): FixtureTile[] {
    return readdirSync(new URL(`${DEEPEST}/`, FEATURES)).flatMap(x => readdirSync(new URL(`${DEEPEST}/${x}/`, FEATURES)).map(file => {
        const tile = { level: DEEPEST, x: Number(x), y: parseInt(file, 10) };
        return { tile, list: decodeFeatures(new Uint8Array(gunzipSync(readFileSync(new URL(`${DEEPEST}/${x}/${file}`, FEATURES))))) };
    }));
}

/** The census leaves out this many metres at the edges of the fixture's terrain: past them, a way has no tile on one side. */
const MARGIN_M = 70;
const [west, north] = worldPixel([config.bounds[0], config.bounds[3]], UNITS), [east, south] = worldPixel([config.bounds[2], config.bounds[1]], UNITS);

/** Whether a world point lies MARGIN_M or more inside the fixture's bounds. */
function inBounds(x: number, y: number): boolean {
    const margin = MARGIN_M / metresPerUnit(y);
    return x > west + margin && x < east - margin && y > north + margin && y < south - margin;
}

/** The grid of the water samples, in metres. */
const WATER_STEP_M = 0.5;

/**
 * The water samples for plants in water: the points of a grid of WATER_STEP_M metres over the tile's own
 * square, in bounds, that lie in a stream's or a river's ribbon (its half-width about its line), a lake or a
 * river area. Rows of 3 numbers: world x, y and the water's height, NaN in a river area, which lies on the
 * drawn ground.
 */
export function waterSamples(tiles: FixtureTile[]): Float64Array {
    const rows: number[] = [];
    for (const { tile, list } of tiles) {
        const side = size(tile.level), x0 = tile.x * side, y0 = tile.y * side, step = WATER_STEP_M / metresPerUnit(y0 + side / 2), cells = Math.ceil(side / step), seen = new Set<number>();
        const range = (lo: number, hi: number, o: number) => [Math.max(0, Math.ceil((lo - o) / step - 0.5)), Math.min(cells - 1, Math.floor((hi - o) / step - 0.5))];
        /** Each grid point in a box once, with the height that `z` gives it, which is undefined out of the water. */
        const scan = (xs: number[], ys: number[], z: (x: number, y: number) => number | undefined) => {
            const [i0, i1] = range(Math.min(...xs), Math.max(...xs), x0), [j0, j1] = range(Math.min(...ys), Math.max(...ys), y0);
            for (let i = i0; i <= i1; i++) for (let j = j0; j <= j1; j++) {
                if (seen.has(i * cells + j)) continue;
                const x = x0 + (i + 0.5) * step, y = y0 + (j + 0.5) * step, height = inBounds(x, y) ? z(x, y) : undefined;
                if (height === undefined) continue;
                seen.add(i * cells + j);
                rows.push(x, y, height);
            }
        };
        const { lines, lakes, areas } = features(list, tile);
        for (const { kind, xy, z, h } of lines) {
            if (kind !== STREAM && kind !== RIVER) continue;
            for (let v = 0; v + 1 < z.length; v++) {
                const [ax, ay, bx, by] = xy.slice(2 * v, 2 * v + 4), reach = h / metresPerUnit(ay), dx = bx - ax, dy = by - ay;
                scan([ax - reach, ax + reach, bx - reach, bx + reach], [ay - reach, ay + reach, by - reach, by + reach], (x, y) => {
                    const u = Math.max(0, Math.min(1, ((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy || 1)));
                    return Math.hypot(x - ax - u * dx, y - ay - u * dy) <= reach ? z[v] + (z[v + 1] - z[v]) * u : undefined;
                });
            }
        }
        for (const { rings, level } of [...lakes, ...areas.map(area => ({ ...area, level: NaN }))]) {
            const all = rings.flat();
            scan(all.filter((_, i) => i % 2 === 0), all.filter((_, i) => i % 2 === 1), (x, y) => (insideRings(rings, x, y) ? level : undefined));
        }
    }
    return new Float64Array(rows);
}
