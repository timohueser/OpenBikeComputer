import { expect, it } from 'vitest';
import { features, metresPerUnit } from '../terrain/bins';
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
    const words = new Int32Array(mesh.vertices), z = new Float32Array(mesh.vertices), rails = new Set<number>();
    for (let i = 0; i < words.length; i += STRUCTURE_VERTEX) {
        if (z[i + 2] > 500.9) rails.add(Math.round((y - words[i + 1]) * unit * 20) / 20);
    }
    expect([...rails].sort((a, b) => a - b)).toEqual([-3, -2.65, 4.15, 4.5]);
});
