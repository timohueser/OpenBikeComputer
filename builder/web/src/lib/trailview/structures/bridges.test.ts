import { expect, it } from 'vitest';
import { features, metresPerUnit, PATH } from '../terrain/bins';
import type { Feature } from '../stream/features';
import { bridges } from './bridges';
import { MeshBuilder, PAINT, rgb, STRUCTURE_VERTEX } from './mesh';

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

it('carries a reversed sidewalk inside one asymmetric slab, with both parapets outside it', () => {
    const tile = { level: 13, x: 4287, y: 2887 };
    const way = (x: number, end: number, y: number, deck = false): Feature => {
        const path = y !== 8000, tags: Feature['tags'] = path ? { highway: 'footway', footway: 'sidewalk' } : { highway: 'residential' };
        if (deck) Object.assign(tags, { bridge: 'yes', layer: '1', levels: 'O 2 A D 8 A O' });
        const zeros = new Float32Array(2), tangent = zeros.map(() => end > x ? 0 : Math.PI);
        const plan = { tangent, along: 0, backward: false, grade: zeros, bank: zeros, side: zeros, walk: zeros, widen: zeros };
        return { kind: path ? 'path' : 'road', tags, geometry: 'line', parts: [{
            outer: false, xy: Float32Array.of(x, y, end, y), z: zeros.map(() => path ? 499.3 : 500), plan,
        }] };
    };
    const list = [way(7900, 8000, 8000), way(8000, 8050, 8000, true), way(8050, 8150, 8000),
        way(8050, 8000, 7986, true), way(7900, 8000, 7986), way(8050, 8150, 7986)];
    const { bridges: slabs, lines } = features(list, tile);
    expect(slabs).toHaveLength(1);
    const b = new MeshBuilder();
    b.bridge(() => bridges(b, list, tile, lines, () => true));
    const mesh = b.mesh()!, y = slabs[0].xy[1], unit = metresPerUnit(y);
    const words = new Int32Array(mesh.vertices), z = new Float32Array(mesh.vertices), rails = new Set<number>();
    for (let i = 0; i < words.length; i += STRUCTURE_VERTEX) {
        if (z[i + 2] > 500.9) rails.add(Math.round((y - words[i + 1]) * unit * 20) / 20);
    }
    expect([...rails].sort((a, b) => a - b)).toEqual([-3, -2.65, 4.15, 4.5]);
    expect(lines.filter(l => l.kind === PATH).map(l => Math.max(...l.z))).toEqual([500, 500]);
    expect(list[4].parts[0].z![1]).toBeCloseTo(499.3);
    const footbridge = structuredClone(list);
    delete footbridge[3].tags.footway;
    expect(features(footbridge, tile).bridges).toHaveLength(2);
});
