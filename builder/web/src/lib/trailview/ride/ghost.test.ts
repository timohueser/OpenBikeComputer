import { expect, it, vi } from 'vitest';
import type { FitSample } from '../../core/fit';
import type { RideRecord } from '../../library/records';
import { Ghost } from './ghost';
import { indoor } from './indoor';

let samples: FitSample[] = [];
vi.mock('../../core/bridge', () => ({ initCore: async () => {} }));
vi.mock('../../ride/samples', () => ({ rideSamples: async () => samples }));

/** Points to the north, one each second, `metres` apart. */
const points = (count: number, metres: number): FitSample[] =>
    Array.from({ length: count }, (_, i) => ({ timeS: 1000 + i, lat: Math.round(47e6 + i * metres / 0.111195), lon: 8e6, segmentStart: !i }));
const ride = { key: 'a', indoor: { route: '', from: 400, to: 1000 } } as RideRecord;

it('goes from where the ride began to where it ended, though its points cut the bends', async () => {
    vi.spyOn(indoor, 'rideFile').mockResolvedValue(new Blob(['ride']));
    // 100 seconds on 600 m of road, of which the points show 580 m.
    samples = points(101, 5.8);
    const ghost = (await Ghost.of(ride))!;
    expect([0, 50, 100, 200].map(seconds => Math.round(ghost.at(400, seconds)))).toEqual([400, 700, 1000, 1000]);
    expect([ghost.covers(400), ghost.covers(999), ghost.covers(300), ghost.covers(1001)]).toEqual([true, true, false, false]);
    for (const none of [[], points(1, 5), points(5, 0)]) {
        samples = none;
        expect(await Ghost.of(ride)).toBeUndefined();
    }
});
