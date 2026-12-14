import { describe, expect, it } from 'vitest';
import type { RideRecord } from '../../lib/library/records';
import { rideItem } from './filter';
import { rowBike } from './rows';

describe('rowBike', () => {
    const bike = (key: string, kind: string) => rideItem({ key, name: key, summary: { start: 0, bike: kind } } as RideRecord);
    const row = (...rides: ReturnType<typeof bike>[]) => ({ kind: 'trip' as const, id: 't', name: 't', rides, at: 0 });

    it('gives the activity that all rides share, and none for two activities', () => {
        expect(rowBike(row(bike('a', 'gravel'), bike('b', 'gravel')))).toBe('gravel');
        expect(rowBike(row(bike('a', 'gravel'), bike('b', 'road')))).toBeUndefined();
    });
});
