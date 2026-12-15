import { describe, expect, it } from 'vitest';
import type { RideRecord } from '../../lib/library/records';
import { rideItem } from './filter';
import { dayText, rowBike } from './rows';

describe('rowBike', () => {
    const bike = (key: string, kind: string) => rideItem({ key, name: key, summary: { start: 0, bike: kind } } as RideRecord);
    const row = (...rides: ReturnType<typeof bike>[]) => ({ kind: 'trip' as const, id: 't', name: 't', rides, at: 0 });

    it('gives the activity that all rides share, and none for two activities', () => {
        expect(rowBike(row(bike('a', 'gravel'), bike('b', 'gravel')))).toBe('gravel');
        expect(rowBike(row(bike('a', 'gravel'), bike('b', 'road')))).toBeUndefined();
    });
});

describe('dayText', () => {
    it('gives the day, the short month and the year, or the parts that the caller names', () => {
        const day = new Date(2026, 9, 24, 15).getTime();
        expect(dayText(day)).toBe('24 Oct 2026');
        expect(dayText(day, { day: 'numeric', month: 'short' })).toBe('24 Oct');
    });
});
