import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { shaderFunctions } from '../../../../test-support/trailview/shader-functions';

const features = readFileSync(new URL('./features.wgsl', import.meta.url), 'utf8');
const value = (source: string, name: string) => Number(new RegExp(`const ${name}: f32 = ([\\d.]+);`).exec(source)?.[1]);

describe('the feature mask', () => {
    it('paints a narrow tread between samples but keeps the outline across incompatible path directions', () => {
        const { path_edge: edge } = shaderFunctions<{ path_edge: (m: number[], span: number, across: number, half: number, outline: number, normals: number[]) => number }>(features, ['path_edge']);
        // A 1.2 m path halfway between columns 1.6 m apart. All four samples lie 0.2 m outside.
        const straight = [-0.8, 0.8, -0.8, 0.8];
        expect(edge(straight, 1.6, 0, 0.6, 0.2, [1, 1, 1, 1])).toBe(-0.6);
        expect(edge(straight, 1.6, -0.6, 0.6, 0.2, [1, 1, 1, 1])).toBe(0);
        expect(edge([-0.8, 0.8, 0.8, -0.8], 1.6, 0, 0.6, 0.2, [1, 1, 1, 1])).toBe(0.2);
        // Two parallel paths 3.2 m apart give the same samples with the opposite normal.
        expect(edge(straight, 1.6, 0, 0.6, 0.2, [2, 2, 2, 2])).toBe(0.2);
        expect(edge([0.8, 0.8, -0.8, -0.8], 1.6, 0, 0.6, 0.2, [4, 4, 4, 4])).toBe(-0.6);
    });

    it('counts a sidewalk way in the placement core without extending to a slope or a bank', () => {
        const source = ['records', 'model'].map(name => readFileSync(new URL(`./${name}.wgsl`, import.meta.url), 'utf8')).join('\n');
        const { m_core: core } = shaderFunctions<{ m_core: (kind: number, surface: number) => boolean }>(source, ['m_core']);
        // Way candidate, sidewalk surface. Band candidates for slope, shoulder, water and bank.
        expect(core(0, 14)).toBe(true);
        expect([1, 3, 9, 10].map(surface => core(3, surface))).toEqual([false, true, false, false]);
    });

    it('keeps a thing off a way by the distance to its core only within the reach of a bin of the records', () => {
        const reach = value(features, 'CORE_REACH_M');
        expect(reach).toBe(value(readFileSync(new URL('./records.wgsl', import.meta.url), 'utf8'), 'M_MARGIN'));
        let mask = {};
        const scope = globalThis as Record<string, unknown>, helpers = { ceil: Math.ceil, lod: () => 18, mask_at: () => mask };
        Object.assign(scope, helpers);
        try {
            const { kept_off: keptOff } = shaderFunctions<{ kept_off: (s: null, clear: number) => boolean }>(features, ['kept_off', 'kept_at']);
            // A way of half-width `half` whose core lies `edge` metres from the point; TAKEN (8) in the flags.
            const kept = (edge: number, clear: number, trodden = false, half = 0.5, flags = 0) => {
                mask = { edge, walk: 0, across: edge + half, trodden, level: 18, kind: { x: 1, y: flags } };
                return keptOff(null, clear);
            };
            for (const trodden of [false, true]) {
                // Past the reach a bin's distance (to a farther edge, or none) decides nothing, whatever crown asks.
                for (const edge of [reach, 4.2, 12.75]) for (const clear of [1, 5, 8]) expect(kept(edge, clear, trodden)).toBe(false);
                expect([kept(2.5, 1, trodden), kept(2.5, 5, trodden)]).toEqual([false, true]);
            }
            // A trodden path measures from its middle: at half-width 0.3 m a core 3.1 m away is still past the reach.
            expect(kept(3.1, 5, true, 0.3)).toBe(false);
            expect(kept(12.75, 0, false, 0.5, 8)).toBe(true);
        } finally {
            for (const name of Object.keys(helpers)) delete scope[name];
        }
    });
});
