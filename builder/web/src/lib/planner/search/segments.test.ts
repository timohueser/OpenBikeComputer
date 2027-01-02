import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { cumulative, type Coordinate } from '../geo';
import type { Edges } from '../routing';
import { climbs, routeSegments } from './segments';

interface ClimbVectors { step_m: number; profiles: { name: string; heights: number[]; climbs: { start_m: number; end_m: number; gain_m: number }[] }[] }
const vectors: ClimbVectors = JSON.parse(readFileSync(new URL('../../../../../../specs/vectors/climbs.json', import.meta.url), 'utf8'));

describe('route segments for search', () => {
    // Five 500 m edges.
    const coordinates = Array.from({ length: 6 }, (_, i): Coordinate => [8, 48 + i * .5 / 111.195]);
    const km = cumulative(coordinates).map(value => Math.round(value * 1000) / 1000);
    it('merges adjacent edges of one kind, and a manual leg gives no edge facts', () => {
        // The last edge is a manual leg: it has no pushing value. The edge before it is routed, so its missing surface is unknown.
        const edges: Edges = {
            surfaces: ['Paved', 'Gravel', 'Dirt', null, null],
            pushing: [false, false, true, true, null],
            closures: [[{ kind: 'mainroad', condition: '80' }], [{ kind: 'private', condition: '' }], null, null, null],
        };
        expect(routeSegments({ coordinates, elevation: [100, 130, 160, 220, 250, 250], edges })).toEqual([
            { kind: 'climb', from: 0, to: km[4], ascent: 150, gradient: 7.5 },
            { kind: 'steep', from: km[2], to: km[3], ascent: 60, gradient: 12 },
            { kind: 'unpaved', from: km[1], to: km[3] },
            { kind: 'unknown_surface', from: km[3], to: km[4] },
            { kind: 'pushing', from: km[2], to: km[4] },
            { kind: 'closure', from: km[1], to: km[2] },
        ]);
    });
    it('finds climbs and descents with the device rule, and steep runs only uphill', () => {
        expect(routeSegments({ coordinates, elevation: [250, 250, 220, 160, 130, 100], edges: {} })).toEqual([
            { kind: 'descent', from: km[1], to: km[5], ascent: 150, gradient: 7.5 },
        ]);
        expect(routeSegments({ coordinates, elevation: [100, 104, 100, 104, 100, 104], edges: {} })).toEqual([]);
    });
    it('finds the climbs of the shared vectors that the device finds', () => {
        for (const { name, heights, climbs: expected } of vectors.profiles) {
            const found = climbs(heights.map((_, i) => i * vectors.step_m), heights).map(({ from, to, gain }) => ({ start_m: from * vectors.step_m, end_m: to * vectors.step_m, gain_m: gain }));
            expect(found, name).toEqual(expected);
        }
    });
});
