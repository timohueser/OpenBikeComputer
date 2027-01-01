import { readFileSync } from 'node:fs';
import { beforeAll, expect, it } from 'vitest';
import { BRIDGE, features, metresPerUnit, ROAD, type Line } from '../terrain/bins';
import type { Feature } from '../stream/features';
import { bridges } from './bridges';
import { MeshBuilder, PAINT, rgb, STRUCTURE_VERTEX } from './mesh';
import { initSync } from './pkg/obc_trailview_parts_bridge';

beforeAll(() => initSync({ module: readFileSync(new URL('./pkg/obc_trailview_parts_bridge_bg.wasm', import.meta.url)) }));

it('keeps the deck top, slab and roof independent before a storey mesh exists', () => {
    const tile = { level: 13, x: 4287, y: 2887 };
    const deck = (kind: string, tags: Feature['tags']) => {
        const list: Feature[] = [{
            kind, tags: { bridge: 'yes', ...tags }, geometry: 'line',
            parts: [{ outer: false, xy: Int32Array.of(8000, 8000, 8040, 8000), z: Float32Array.of(500, 500) }],
        }];
        const b = new MeshBuilder();
        b.bridge(() => bridges(b, list, tile, features(list, tile).lines, () => true));
        const mesh = b.mesh()!, colours = new Uint32Array(mesh.vertices).filter((_, i) => i % STRUCTURE_VERTEX === 3);
        return { colours, roof: mesh.indices.length > mesh.decks! };
    };
    const foot = { highway: 'footway' }, planks = rgb('#7d5c3d'), timber = rgb('#5d4430'), steel = rgb('#4a4d50');
    const paint = (code: number) => (PAINT << 24) | code;
    const beam = deck('road', { highway: 'track', surface: 'gravel' });
    expect(beam.colours).toContain(paint(3));
    const walk = deck('path', { ...foot, footway: 'sidewalk' });
    expect(walk.colours).toContain(paint(2));
    expect(walk.colours).toContain(steel);
    expect(walk.colours).not.toContain(timber);
    const cable = deck('path', { ...foot, bridge: 'covered', 'bridge:structure': 'simple-suspension' });
    expect(cable.roof).toBe(true);
    expect(cable.colours).toContain(steel);
    expect(cable.colours).toContain(planks);
    expect(deck('path', foot).colours).toContain(timber);
    expect(deck('railway', { railway: 'rail' }).colours).toContain(paint(9));
});

it('carries a baked sidewalk inside one asymmetric slab, with both parapets outside it', () => {
    const tile = { level: 13, x: 4287, y: 2887 };
    const zeros = new Float32Array(2);
    const list: Feature[] = [{
        kind: 'road', tags: { highway: 'residential', bridge: 'yes', levels: 'O 2 A D 8 A O' }, geometry: 'line', parts: [{
            outer: false, xy: Float32Array.of(8000, 8000, 8050, 8000), z: Float32Array.of(500, 500),
            plan: { tangent: zeros, along: 0, backward: false, grade: zeros, bank: zeros, side: zeros, walk: Float32Array.of(1, 0), widen: zeros },
        }],
    }];
    const { bridges: slabs, lines } = features(list, tile);
    expect(slabs).toHaveLength(1);
    const b = new MeshBuilder();
    b.bridge(() => bridges(b, list, tile, lines, () => true));
    const mesh = b.mesh()!, y = slabs[0].xy[1], unit = metresPerUnit(y);
    const words = new Int32Array(mesh.vertices), z = new Float32Array(mesh.vertices), rails = new Set<number>(), slab: number[] = [], walk: number[] = [];
    for (let i = 0; i < words.length; i += STRUCTURE_VERTEX) {
        const at = (words[i] - slabs[0].xy[0]) * unit;
        if (z[i + 2] < 500) slab.push(at);
        if (words[i + 3] === rgb('#a8a59c')) walk.push(at);
        if (z[i + 2] > 500.9) rails.add(Math.round((y - words[i + 1]) * unit * 20) / 20);
    }
    expect(Math.min(...slab)).toBeCloseTo(2, 1);
    expect(Math.max(...slab)).toBeCloseTo(8, 1);
    expect(Math.min(...walk)).toBe(0);
    expect(Math.max(...walk)).toBeCloseTo((lines[0].xy[2] - lines[0].xy[0]) * unit, 1);
    expect([...rails].sort((a, b) => a - b)).toEqual([-3, -2.65, 4.15, 4.5]);
});

it('clips both senses of a stroke to the tile part, leaving a hidden gap even at a T', () => {
    const tile = { level: 13, x: 4287, y: 2887 }, y = tile.y * 2 ** 17, unit = metresPerUnit(y);
    const through: Line = { kind: ROAD, xy: [0, y - 500, 0, y, 0, y + 500], z: [5, 5, 5], h: 3, profile: 0, code: 2 };
    const levels = 'O 12 A D 16 C H 19 C D 22 A O';
    const ranges = (stroke?: Line['stroke'], tunnel = 'no') => {
        const line: Line = { ...through, kind: BRIDGE, xy: [0, y, 10 / unit, y], z: [5, 5], bridge: { levels, tunnel }, stroke };
        const b = new MeshBuilder();
        b.bridge(() => bridges(b, [], tile, [through, line], () => true));
        const mesh = b.mesh()!, words = new Int32Array(mesh.vertices), spans: number[][] = [];
        for (let i = 0; i < mesh.indices.length; i += 3) {
            const xs = Array.from(mesh.indices.slice(i, i + 3), k => words[k * STRUCTURE_VERTEX] * unit);
            const lo = Math.min(...xs), hi = Math.max(...xs), last = spans.at(-1);
            if (hi === lo) continue;
            if (last && last[1] >= lo) last[1] = Math.max(last[1], hi);
            else spans.push([lo, hi]);
        }
        return spans.map(pair => pair.map(x => Math.round(x * 10) / 10));
    };
    expect(ranges({ at: 13, sign: 1 })).toEqual([[0, 3], [6, 9]]);
    expect(ranges({ at: 21, sign: -1 })).toEqual([[0, 2], [5, 9]]);
    expect(ranges({ at: 21, sign: -1 }, 'yes')).toEqual([[3, 10]]);
    expect(ranges()).toEqual([[3, 10]]);
});
