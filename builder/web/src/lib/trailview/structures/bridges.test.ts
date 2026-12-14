import { expect, it } from 'vitest';
import { features } from '../terrain/bins';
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
