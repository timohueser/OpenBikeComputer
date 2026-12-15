import { expect, it } from 'vitest';
import { matchHouses, liftAt, VENUE_MASK } from './venues';
import { EXTENT, DEEPEST, unitScale } from './stream/features';

it('styles every piece of a rotated hotel with a café, leaving a separate house and all other bits intact', () => {
    const records = new Uint32Array(24), floats = new Float32Array(records.buffer);
    for (const i of [0, 8, 16]) {
        records.set([20 + i, 30], i);
        floats.set([Math.PI / 2, 20, 6, 8, 1], i + 2);
        records[i + 7] = ((i === 16 ? 12 : 11) << 16) | 0x941;
    }
    const original = records.slice();
    const place = { kind: 'hotel', category: 'hotel', lon: 0, lat: 0, id: 1 } as const;
    matchHouses(records, [{ place, x: 20, y: 38, style: 2 }, { place, x: 28, y: 30, style: 3 }]);
    expect([7, 15, 23].map(i => (records[i] & VENUE_MASK) >> 12)).toEqual([2, 2, 0]);
    for (const i of [7, 15]) records[i] &= ~VENUE_MASK;
    expect(records).toEqual(original);
});

it('picks the station and the middle of a cable span but leaves nearby terrain quiet', () => {
    const pick = (x: number, y: number) => liftAt([{
        kind: 'aerialway', geometry: 'line', tags: { aerialway: 'gondola', name: 'Summit' },
        parts: [{ outer: false, xy: new Int32Array([100, 100, 1100, 100]), z: null }],
    }], (EXTENT + x) * unitScale(DEEPEST), (4096 * EXTENT + y) * unitScale(DEEPEST), [0, 0]);
    expect(pick(100, 100)?.type).toBe('Gondola station');
    expect(pick(600, 100)?.type).toBe('Gondola');
    expect(pick(600, 190)).toBeUndefined();
});
