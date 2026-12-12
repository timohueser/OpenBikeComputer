import { describe, expect, it } from 'vitest';
import { EXTENT, unitScale, type Feature } from '../stream/features';
import { features, flowsThrough, GRID, nodeStamps, RECORD, STREAM } from './bins';
import { DRAPED, longestEdge, WATER_VERTEX, waterMesh } from './water-mesh';

/** A zoom-12 tile at Engelberg, 16384 tile units of about 0.4 m; world units per tile unit. */
const TILE = { level: 12, x: 2143, y: 1444 }, SCALE = unitScale(TILE.level);
const X0 = TILE.x * EXTENT * SCALE, Y0 = TILE.y * EXTENT * SCALE;
/** The south-west level-13 node of the tile: tile units 0 to 8192 in x and 8192 to 16384 in y; a mesh cell of 128 of them. */
const NODE = { level: 13, x: 2 * TILE.x, y: 2 * TILE.y + 1 }, CELL = 128 * SCALE, TEXEL = 32 * SCALE;
/** A square lake 3.3 km across, and a river 20 m wide that flows east, down from 1010 m to 1000 m. */
const lake = { kind: 'lake', tags: {}, parts: [{ outer: true, xy: new Int32Array([2000, 2000, 10000, 2000, 10000, 10000, 2000, 10000]), z: new Float32Array(4).fill(1000) }] };
const river = { kind: 'river', tags: { waterway: 'river', width: '20' }, parts: [{ outer: false, xy: new Int32Array([1000, 14000, 14000, 15000]), z: new Float32Array([1010, 1000]) }] };

/** A level-9 node at Sheep's Head, the north-west quarter of its zoom-8 feature tile, about 49 km across. */
const COARSE_TILE = { level: 8, x: 121, y: 85 }, COARSE = { level: 9, x: 242, y: 170 };
/** The sea south of a coast that zigzags 300 tile units north and south at 400 vertices across the node. */
const COAST = 400;
const coastal = { kind: 'sea', tags: {}, parts: [{ outer: true, z: new Float32Array(COAST + 2), xy: new Int32Array([
    ...Array.from({ length: COAST }, (_, i) => [Math.round(i * 8192 / (COAST - 1)), 4096 + (i % 2 ? 300 : -300)]).flat(), 8400, 8400, -200, 8400,
]) }] };

describe('the water mesh of a node', () => {
    const mesh = waterMesh([lake, river] as Feature[], TILE, NODE)!;
    const ints = new Int32Array(mesh.vertices), floats = new Float32Array(mesh.vertices);
    const vertices = Array.from({ length: ints.length / WATER_VERTEX }, (_, i) => ({
        x: ints[WATER_VERTEX * i], y: ints[WATER_VERTEX * i + 1], level: floats[WATER_VERTEX * i + 2],
        across: [floats[WATER_VERTEX * i + 3], floats[WATER_VERTEX * i + 4]], half: floats[WATER_VERTEX * i + 5],
    }));
    const triangles = Array.from({ length: mesh.indices.length / 3 }, (_, t) => [0, 1, 2].map(k => vertices[mesh.indices[3 * t + k]]));

    it('cuts a lake to the node, and a texel past it, into triangles that cover it, no edge longer than the longest edge of the node and no vertex on the edge of another triangle', () => {
        const surface = triangles.filter(t => t.every(v => v.half === 0)), box = [2000 * SCALE, 8192 * SCALE - TEXEL, 8192 * SCALE + TEXEL, 10000 * SCALE];
        const area = surface.reduce((sum, [a, b, c]) => sum + Math.abs((b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y)) / 2, 0);
        expect(area / ((box[2] - box[0]) * (box[3] - box[1]))).toBeCloseTo(1, 5);
        const uses = new Map<string, number>();
        for (const t of surface) for (let k = 0; k < 3; k++) {
            const [a, b] = [t[k], t[(k + 1) % 3]];
            expect(Math.hypot(a.x - b.x, a.y - b.y)).toBeLessThanOrEqual(longestEdge(NODE));
            const name = [a, b].map(({ x, y }) => `${x},${y}`).sort().join(' ');
            uses.set(name, (uses.get(name) ?? 0) + 1);
        }
        // An edge with one triangle lies on the outline of the cut lake; every other edge has two.
        for (const [name, count] of uses) {
            const ends = name.split(' ').map(end => end.split(',').map(Number)).map(([x, y]) => [x - X0, y - Y0]);
            const outline = [0, 2].some(i => ends.every(([x]) => x === box[i])) || [1, 3].some(i => ends.every(([, y]) => y === box[i]));
            expect(count === 2 || (count === 1 && outline), name).toBe(true);
        }
    });

    it('lays a river along its line as pairs across it, a mesh cell apart at most, before the lake', () => {
        const ribbon = vertices.filter(v => v.half !== 0);
        expect(ribbon.length).toBeGreaterThan(4);
        for (let i = 0; i < ribbon.length; i += 2) {
            const [left, right] = [ribbon[i], ribbon[i + 1]];
            expect([left.half, right.half]).toEqual([10, -10]);
            expect(left.across[0] + right.across[0]).toBeCloseTo(0);
            expect(left.across[1] + right.across[1]).toBeCloseTo(0);
            if (i) expect(Math.hypot(left.x - ribbon[i - 2].x, left.y - ribbon[i - 2].y)).toBeLessThanOrEqual(CELL + 1);
        }
        const lakes = triangles.findIndex(t => t.every(v => v.half === 0));
        expect(lakes).toBeGreaterThan(0);
        expect(triangles.slice(lakes).every(t => t.every(v => v.half === 0))).toBe(true);
    });

    it('draws the sea after the lakes at its level, and a river area after both, on the drawn surface, in triangles of 4 mesh cells at most that cover it', () => {
        const strip = { kind: 'river-area', tags: {}, parts: [{ outer: true, xy: new Int32Array([2000, 11000, 8000, 11000, 8000, 13000, 2000, 13000]) }] };
        const sea = { kind: 'sea', tags: {}, parts: [{ outer: true, xy: new Int32Array([-9000, 9000, 1000, 9000, 1000, 16000, -9000, 16000]), z: new Float32Array(4) }] };
        const withArea = waterMesh([lake, river, strip, sea] as Feature[], TILE, NODE)!, words = new Float32Array(withArea.vertices), ints = new Int32Array(withArea.vertices);
        expect(withArea.indices.slice(0, withArea.ribbons + withArea.lakes)).toEqual(mesh.indices);
        const seas = withArea.indices.slice(withArea.ribbons + withArea.lakes, withArea.ribbons + withArea.lakes + withArea.seas);
        expect(seas.length).toBeGreaterThan(0);
        for (const v of seas) expect(words[WATER_VERTEX * v + 2]).toBe(0);
        const area = withArea.indices.slice(withArea.ribbons + withArea.lakes + withArea.seas);
        let covered = 0;
        for (let t = 0; t < area.length; t += 3) {
            const [a, b, c] = [0, 1, 2].map(k => area[t + k]);
            for (const v of [a, b, c]) expect(words[WATER_VERTEX * v + 2]).toBe(Math.fround(DRAPED));
            const [ax, ay, bx, by, cx, cy] = [a, b, c].flatMap(v => [ints[WATER_VERTEX * v], ints[WATER_VERTEX * v + 1]]);
            for (const [px, py, qx, qy] of [[ax, ay, bx, by], [bx, by, cx, cy], [cx, cy, ax, ay]]) expect(Math.hypot(px - qx, py - qy)).toBeLessThanOrEqual(4 * CELL + 1);
            covered += Math.abs((bx - ax) * (cy - ay) - (cx - ax) * (by - ay)) / 2;
        }
        expect(covered / (6000 * 2000 * SCALE * SCALE)).toBeCloseTo(1, 5);
    });

    it('takes a channel through a narrow area but not one on an island or touching just a corner', () => {
        const rings = [[10, -5, 20, -5, 20, 5, 10, 5], [12, -2, 18, -2, 18, 2, 12, 2]];
        expect(flowsThrough(rings, [0, 0, 100, 0], 0)).toBe(true);
        expect(flowsThrough(rings, [0, 0, 10, 0], 0)).toBe(true);
        expect(flowsThrough(rings, [17, 0, 13, 0], 0)).toBe(false);
        expect(flowsThrough(rings, [0, -5, 20, 15], 0)).toBe(false);
        for (const [a, b] of [[0, 100], [100, 0]]) {
            expect(flowsThrough(rings, [a, -5, b, -5], 0)).toBe(true);
            expect(flowsThrough(rings, [a, 5, b, 5], 0)).toBe(false);
        }
    });

    it('holds a stream area to its solved level even with another stream alongside it', () => {
        const node = { level: 18, x: TILE.x * 64, y: TILE.y * 64 };
        const stream = (y: number, h: number, end = 250) => ({ kind: 'stream', tags: {}, parts: [{ outer: false, xy: new Int32Array([0, y, end, y]), z: new Float32Array([h, h]) }] });
        const area = { kind: 'river-area', tags: {}, parts: [{ outer: true, xy: new Int32Array([20, 100, 80, 100, 80, 120, 20, 120]) }] };
        const list = [stream(110, 512), stream(121, 519), stream(115, 530, 0), area] as Feature[];
        const m = waterMesh(list, TILE, node)!, levels = new Float32Array(m.vertices);
        const points = new Set(m.indices.slice(m.ribbons));
        expect(points.size).toBeGreaterThan(0);
        for (const v of points) expect(levels[WATER_VERTEX * v + 2]).toBe(512);
        const { data, heights } = nodeStamps(list, TILE, node);
        expect(heights).toBe(true);
        const start = 2 + GRID * GRID + 1 + data![1];
        const kinds = Array.from({ length: data![0] }, (_, i) => data![start + RECORD * i + 4]);
        expect(kinds.filter(k => k === STREAM)).toHaveLength(1);
    });

    it('keeps the sea on a coarse node to a few times the triangles of its outline: its lift allows long edges', () => {
        // Edges of 1 km would take about 5000 triangles to fill the node alone.
        const mesh = waterMesh([coastal] as Feature[], COARSE_TILE, COARSE)!;
        expect(mesh.seas).toBeLessThanOrEqual(3 * 3 * COAST);
    });
});

describe('a culvert of a stream', () => {
    /** Tile units of about 0.4 m: a stream, its culvert of about 40 m or 400 m, and the stream that goes on. */
    const stream = (xy: number[]) => ({ kind: 'stream', tags: { waterway: 'stream' }, parts: [{ outer: false, xy: new Int32Array(xy), z: new Float32Array([1001, 1000]) }] });
    const culvert = (xy: number[]) => ({ kind: 'stream', tags: { waterway: 'stream', tunnel: 'culvert' }, parts: [{ outer: false, xy: new Int32Array(xy), z: null }] });
    const lines = (list: unknown[]) => features(list as Feature[], TILE).lines.filter(({ kind }) => kind === STREAM);
    const before = [1000, 1000, 2000, 1000], after = [2100, 1000, 3000, 1000];

    it('draws no ribbon: the streams on either side keep their own lines, however short it is', () => {
        for (const piece of [[2000, 1000, 2100, 1000], [2000, 1000, 3000, 1000]]) expect(lines([stream(before), culvert(piece), stream(after)]).map(({ xy }) => xy.length / 2)).toEqual([2, 2]);
    });
});
