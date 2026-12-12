import { readFileSync } from 'node:fs';
import { gunzipSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import { decodeFeatures, unitScale, type Feature } from '../stream/features';
import { features, metresPerUnit, portalDepth, TUNNEL, worldPoint, type Line } from '../terrain/bins';
import { PARAPET_M } from './clearance';
import { MeshBuilder, rgb, STRUCTURE_VERTEX } from './mesh';
import { boreHalf, portalBox, roadOpenings, tunnels } from './tunnels';

/** A zoom 13 tile at Engelberg: its footway tunnel steepens inside the boxes of its portals. About 0.2 m per tile unit. */
const TILE = { level: 13, x: 4287, y: 2887 };
const tunnel = (list: Feature[]) => features(list, TILE).lines.find(line => line.kind === TUNNEL && line.deck! < 3)!;
const way = (kind: string, tags: Record<string, string>, xy: number[], z: number[]): Feature => ({ kind, tags, geometry: 'line', parts: [{ outer: false, xy: Int32Array.from(xy), z: Float32Array.from(z) }] });
const metres = (line: Line, v: number, w: number) => Math.hypot(line.xy[2 * w] - line.xy[2 * v], line.xy[2 * w + 1] - line.xy[2 * v + 1]) * metresPerUnit(line.xy[2 * v + 1]);

/** The box of each portal keeps its foot under the bore's floor and its roof over the bore's crown at each vertex in it. */
function expectAroundBore(line: Line) {
    const n = line.z.length;
    for (const [from, to] of [[0, n - 1], [n - 1, 0]]) {
        const [depth, , roof, foot, rise] = portalBox(line, from, to), step = Math.sign(to - from);
        for (let v = from, s = 0; v !== to; v += step) {
            s += metres(line, v, v + step);
            if (s > depth) break;
            expect(foot + rise * s - line.z[v + step]).toBeLessThanOrEqual(foot - line.z[from] + 1e-6);
            expect(roof + rise * s - line.z[v + step] - line.deck!).toBeGreaterThanOrEqual(-1e-6);
        }
    }
}

describe('the box of a portal', () => {
    it('sets only the facing wing on the edge of a descending ramp within the portal height', () => {
        const head = (height: number, converging = false) => features([
            way('road', { highway: 'motorway', bridge: 'yes' }, [7900, 8000, 8000, 8000], [1000, 1000]),
            way('tunnel', { highway: 'motorway', tunnel: 'yes', parts: 'none free' }, [8000, 8000, 8500, 8000], [1000, 1000]),
            way('road', { highway: 'motorway_link', bridge: 'yes', width: '6' }, converging ? [7900, 7935, 8100, 7975] : [7900, 7975, 8100, 7935], [height + 1, height - 1]),
        ], TILE).lines.find(l => l.kind === TUNNEL)!;
        const adjacent = head(997);
        const projected = 45 * unitScale(TILE.level) * metresPerUnit(adjacent.xy[1]) - (3 + PARAPET_M) * Math.hypot(1, 0.2);
        expect(adjacent.portalRoom![0][1]).toBeCloseTo(projected, 5);
        const depth = portalDepth(adjacent.xy[1]);
        expect(adjacent.portalDrop![0][1]).toBeCloseTo(3 + depth / (100 * unitScale(TILE.level) * metresPerUnit(adjacent.xy[1])), 5);
        // Where the ramp converges, its far end constrains the wall, even if the wing fits.
        const narrowing = head(997, true);
        expect(narrowing.portalRoom![0][1]).toBeCloseTo(projected - depth * 0.2, 5);
        expect(boreHalf(narrowing)).toBeGreaterThanOrEqual(narrowing.h / 2);
        expect(portalBox(narrowing, 0, narrowing.z.length - 1)[1]).toBeLessThanOrEqual(narrowing.portalRoom![0][1]);
        expect(head(990).portalRoom).toBeUndefined();
    });

    it('fits parallel portals between neighbouring bores on the same level', () => {
        const road = (y: number, z: number) => [
            way('road', { highway: 'motorway' }, [7900, y, 8000, y], [z, z]),
            way('tunnel', { highway: 'motorway', tunnel: 'yes', parts: 'arch none' }, [8000, y, 8500, y], [z, z]),
        ];
        const pair = (z: number) => features([...road(8000, 1000), ...road(8054, z)], TILE).lines.filter(l => l.kind === TUNNEL);
        const adjacent = pair(1000), stacked = pair(1010);
        const width = (lines: Line[]) => lines.reduce((w, l) => w + portalBox(l, 0, l.z.length - 1)[1], 0);
        const spacing = Math.abs(adjacent[0].xy[1] - adjacent[1].xy[1]) * metresPerUnit(adjacent[0].xy[1]);
        expect(width(adjacent)).toBeLessThan(spacing);
        expect(width(stacked)).toBeGreaterThan(spacing);
    });

    it('shares one entrance across overlapping staggered roads without chaining between levels', () => {
        const mouths = (step: number) => features([0, 1, 2].flatMap(i => {
            const x = 8000 + i * 26, y = 8000 + i * 38, z = 1000 + i * step;
            return [
                way('road', { highway: 'motorway' }, [7900, y, x, y], [z, z]),
                way('tunnel', { highway: 'motorway', tunnel: 'yes', parts: 'none free' }, [x, y, 8500, y], [z, z]),
            ];
        }), TILE).lines.filter(l => l.kind === TUNNEL);
        const lines = mouths(0.25), heads = roadOpenings(lines);
        expect(heads.size).toBe(3);
        expect(lines.map(l => !!heads.get(l)?.[0].head)).toEqual([true, false, false]);
        expect(heads.get(lines[1])![0].open).toEqual([-1, 1]);
        expect(heads.get(lines[0])![0].head!.half).toBeGreaterThan(metresPerUnit(lines[0].xy[1]) * 38 * unitScale(TILE.level));
        expect(roadOpenings(mouths(0.75)).size).toBe(2);
        expect(roadOpenings(mouths(6)).size).toBe(0);
    });

    it('contains both edges and stays below both floors through a divergent entrance', () => {
        const y = 2 ** 29, m = 1 / metresPerUnit(y);
        const bore = (h: number, x: number, offset: number, turn: number, z: number): Line => ({
            kind: TUNNEL, h, deck: 5, abut: [true, false], code: 1, profile: 1, parts: 'none free',
            xy: [x * m, y - offset * m, (x + 100) * m, y - (offset + turn) * m], z: [z, z - 2],
        });
        const main = bore(10, 0, 0, 0, 1000), narrow = bore(2, 1, 1, 0, 999.25);
        const shared = roadOpenings([main, narrow]).get(main)![0].head!;
        expect(shared.half - Math.abs(shared.shift)).toBeGreaterThanOrEqual(boreHalf(main));
        expect(shared.floor).toBeLessThan(999.25 - 0.02 * (shared.depth - 1));
        const a = bore(6, 0, 0, 0, 1000), b = bore(6, 7, 8, 14, 1000);
        const head = roadOpenings([b, a]).get(a)![0].head!;
        expect(head.shift + head.half).toBeGreaterThan(8 + 0.14 * (head.depth - 7) + b.h);
    });

    it('leaves a footway open only where the measured uncovered collar spans the whole access leg', () => {
        const path = (collar: string) => tunnel([
            way('path', { highway: 'footway' }, [7950, 8000, 8000, 8000], [1000, 1000]),
            way('tunnel', { highway: 'footway', tunnel: 'yes', parts: 'box none' }, [8000, 8000, 8050, 8000], [1000, 998]),
            way('path', { highway: 'footway' }, [8050, 8000, 8050, 8200], [998, 998]),
            { kind: 'tunnel-end', geometry: 'point', parts: [], tags: { part: 'box', shift: '0', collar, way: worldPoint(TILE, [8000, 8000], 0).map(v => v * 16).join(' ') } },
        ]);
        expect(path('12').ramp).toBe(true);
        expect(path('3').ramp).toBeFalsy();
    });

    it('keeps its foot under the bore floor and its roof over the crown, and ends at the other end of a short tunnel where that is a portal', () => {
        expectAroundBore(tunnel(decodeFeatures(new Uint8Array(gunzipSync(readFileSync(new URL(`../../../../tests/browser/trailview/fixture/features/13/${TILE.x}/${TILE.y}.bin`, import.meta.url)))))));
        // Flat for a metre, then 15 % up, 10 m long: a path meets the ground at its first end, and at the other end in `both`.
        const bore = way('tunnel', { highway: 'footway', tunnel: 'yes' }, [8000, 8000, 8005, 8000, 8049, 8000], [1000, 1000, 1001.35]);
        const before = way('path', { highway: 'footway' }, [7950, 8000, 8000, 8000], [1000, 1000]), after = way('path', { highway: 'footway' }, [8049, 8000, 8100, 8000], [1001.35, 1001.35]);
        const both = tunnel([bore, before, after]), one = tunnel([bore, before]), length = metres(both, 0, 1) + metres(both, 1, 2);
        expectAroundBore(both);
        expect(portalBox(both, 0, 2)[0]).toBeCloseTo(length, 6);
        expect(portalBox(one, 0, 2)[0]).toBeGreaterThan(length + 1);
    });
});

/** The faces in the dark of a bore's end that always draw, of the tunnels of a list: per face its corners in world units east and north, and metres up. */
function shut(list: Feature[]): number[][][] {
    const b = new MeshBuilder();
    tunnels(b, features(list, TILE).lines, () => true);
    const { vertices, indices } = b.mesh()!, ints = new Int32Array(vertices), words = new Uint32Array(vertices), floats = new Float32Array(vertices);
    const corner = (i: number) => [ints[STRUCTURE_VERTEX * i], -ints[STRUCTURE_VERTEX * i + 1], floats[STRUCTURE_VERTEX * i + 2]];
    const faces = Array.from({ length: indices.length / 3 }, (_, k) => [...indices.slice(3 * k, 3 * k + 3)]);
    return faces.filter(face => face.every(i => words[STRUCTURE_VERTEX * i + 3] === rgb('#0a0a0b'))).map(face => face.map(corner));
}

describe('the end of a tunnel', () => {
    it('is shut by a dark face seen from inside where the bake closes it: a free part with no collar', () => {
        // East from a path, 10 m, then on as a second tunnel.
        const bore = way('tunnel', { highway: 'footway', tunnel: 'yes', parts: 'none free' }, [8000, 8000, 8049, 8000], [1000, 1000]);
        const before = way('path', { highway: 'footway' }, [7950, 8000, 8000, 8000], [1000, 1000]);
        const onward = way('tunnel', { highway: 'footway', tunnel: 'yes', parts: 'none free' }, [8049, 8000, 8100, 8000], [1000, 1000]);
        const world = (x: number) => worldPoint(TILE, [x, 8000], 0);
        // The bake's head of the way that ends at x, with its part and the collar of its hole.
        const head = (x: number, part: string, collar: string): Feature => ({
            kind: 'tunnel-end', tags: { part, collar, way: world(x).map(v => v * 16).join(' ') }, geometry: 'point',
            parts: [{ outer: false, xy: Int32Array.from([x, 8000]), z: Float32Array.from([1000]) }],
        });
        const places = (faces: number[][][]) => [...new Set(faces.flat().map(([x]) => x))];
        const end = shut([bore, before, head(8049, 'free', '0')]);
        expect(places(end)).toEqual([world(8049)[0]]);
        // Each face turns to the west, into the bore: (b - a) × (c - a) points west.
        for (const [a, b, c] of end) expect((b[1] - a[1]) * (c[2] - a[2]) - (b[2] - a[2]) * (c[1] - a[1])).toBeLessThan(0);
        // Its first covered metre 40 m out: the end stands out of the hill. No head: no verdict.
        expect(shut([bore, before, head(8049, 'free', '40')])).toEqual([]);
        expect(shut([bore, before, head(8049, 'rock', '0')])).toEqual([]);
        expect(shut([bore, before])).toEqual([]);
        expect(places(shut([bore, before, onward, head(8100, 'free', '0')]))).toEqual([world(8100)[0]]);
    });
});
