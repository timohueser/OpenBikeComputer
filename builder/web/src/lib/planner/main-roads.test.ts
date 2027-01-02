import { expect, it, onTestFinished } from 'vitest';
import { settings } from '../settings/settings.svelte';
import type { Coordinate } from './geo';
import { mainRoadLabel, mainRoadStretches } from './main-roads';

/** A line east along the equator; each piece is its metres, in edges of 50 m, and the limit of the main road, or 0. */
function line(...pieces: [metres: number, limit: number][]) {
    const limits = pieces.flatMap(([metres, limit]) => Array<number>(metres / 50).fill(limit));
    return {
        coordinates: Array.from({ length: limits.length + 1 }, (_, i): Coordinate => [i * 50 / 111_195, 0]),
        edges: { closures: limits.map(limit => limit ? [{ kind: 'mainroad' as const, condition: `${limit}` }] : null) },
    };
}
const found = (...pieces: [number, number][]) => mainRoadStretches(line(...pieces), 'touring').map(({ at, km, limit }) => [at.toFixed(2), km.toFixed(2), limit]);

it('notes a long stretch on a main road, and a longer one for a road bike', () => {
    expect(found([1000, 0], [2050, 80], [500, 0])).toEqual([['1.00', '2.05', 80]]);
    expect(found([1000, 0], [1900, 80], [500, 0])).toEqual([]);
    expect(mainRoadStretches(line([4900, 80]), 'road')).toEqual([]);
    expect(mainRoadStretches(line([5050, 80]), 'road')).toHaveLength(1);
    expect(mainRoadStretches(undefined, 'touring')).toEqual([]);
});

it('follows a stretch over a short break, and counts no crossing', () => {
    expect(found([1200, 60], [450, 0], [1200, 80])).toEqual([['0.00', '2.40', 80]]);
    expect(found([1200, 60], [550, 0], [1200, 80])).toEqual([]);
    expect(found([1950, 80], [100, 0], [50, 80], [100, 0], [50, 80])).toEqual([]);
    const [stretch] = mainRoadStretches(line([1200, 60], [450, 0], [1200, 80]), 'touring');
    expect(stretch.coordinates).toEqual(line([1200, 60], [450, 0], [1200, 80]).coordinates);
});

it('gives the limit in the units of the rider', () => {
    const [stretch] = mainRoadStretches(line([2500, 97]), 'touring');
    expect(mainRoadLabel(stretch)).toBe('Main road, limit up to 97\u00a0km/h, no cycle lane mapped');
    settings.units = 'mi';
    onTestFinished(() => { settings.units = 'km'; });
    expect(mainRoadLabel(stretch)).toBe('Main road, limit up to 60\u00a0mph, no cycle lane mapped');
});
