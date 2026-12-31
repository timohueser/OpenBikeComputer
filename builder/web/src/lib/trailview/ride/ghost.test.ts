import { beforeEach, expect, it, vi } from 'vitest';
import type { FitSample } from '../../core/fit';
import type { RideRecord } from '../../library/records';
import { Ghost } from './ghost';
import { indoor } from './indoor';

let samples: FitSample[] = [];
vi.mock('../../core/bridge', () => ({ initCore: async () => {} }));
vi.mock('../../ride/samples', () => ({ rideSamples: async () => samples }));

/** A point to the north for each second, of a rider at `speedMps`. */
const points = (count: number, speedMps: number): FitSample[] =>
    Array.from({ length: count }, (_, i) => ({ timeS: 1000 + i, lat: Math.round(47e6 + i * speedMps / 0.111195), lon: 8e6, segmentStart: !i, speedMps }));
const ride = { key: 'a', indoor: { route: '', from: 400, to: 1000 } } as RideRecord;

beforeEach(() => void vi.spyOn(indoor, 'rideFile').mockResolvedValue(new Blob(['ride'])));

it('rides on from where the ride began, and waits where it ended', async () => {
    samples = points(101, 6);
    const ghost = (await Ghost.of(ride))!;
    expect([0, 50, 100, 200].map(seconds => Math.round(ghost.at(400, seconds)))).toEqual([400, 700, 1000, 1000]);
    expect([ghost.covers(400), ghost.covers(999), ghost.covers(300), ghost.covers(1001)]).toEqual([true, true, false, false]);
    for (const none of [[], points(1, 5), points(5, 0)]) {
        samples = none;
        expect((await Ghost.of(ride))!.covers(400)).toBe(false);
    }
});

it('is where the ride was at each second, also with all the bends in one part and a rest after them', async () => {
    // 50 s at 4 m/s through bends that the points cut to 3 m, a minute of rest, then 50 s at 8 m/s.
    samples = points(101, 0).map((point, i) => ({
        ...point, timeS: point.timeS + (i > 50 ? 60 : 0), lat: Math.round(47e6 + (3 * Math.min(i, 50) + 8 * Math.max(i - 50, 0)) / 0.111195),
        segmentStart: !i || i === 51, speedMps: i > 50 ? 8 : 4,
    }));
    const ghost = (await Ghost.of(ride))!;
    expect([25, 50, 75, 100].map(seconds => Math.round(ghost.at(400, seconds)))).toEqual([500, 600, 798, 998]);
});
