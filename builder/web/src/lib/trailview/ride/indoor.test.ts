import 'fake-indexeddb/auto';
import { describe, expect, it } from 'vitest';
import type { RideRecord, RouteSummary } from '../../library/records';
import { lineCoordinates } from '../../library/summary';
import type { Coordinate } from '../../planner/geo';
import { routeKey, sameRoute, stopped, unfinished } from './indoor';

const line: Coordinate[] = [[8.2926, 46.624], [8.31, 46.59], [8.3373, 46.5615]];
const ended = (to: number) => ({ indoor: { route: '', from: 0, to } }) as RideRecord;

describe('a route that was ridden before', () => {
    it('is the same route after new map data, and another one with another end or another way', () => {
        const key = routeKey(line, 12_360);
        expect(sameRoute(key, routeKey([[8.2931, 46.6246], ...line.slice(1)], 12_440))).toBe(true);
        expect(sameRoute(key, routeKey(line, 12_900))).toBe(false);
        expect(sameRoute(key, routeKey([[8.2976, 46.624], ...line.slice(1)], 12_360))).toBe(false);
        expect(sameRoute(key, routeKey([...line].reverse(), 12_360))).toBe(false);
    });

    it('goes on from where the ride stopped, but not from its ends', () => {
        expect([stopped(ended(6200), 12_360), stopped(ended(40), 12_360), stopped(ended(12_359), 12_360), stopped(undefined, 12_360)]).toEqual([6200, undefined, undefined, undefined]);
    });

    it('waits to go on until a later ride on it reaches the end, and only as long as its line is the same', () => {
        const pass = { name: 'Pass', summary: { line: line.flat(), lengthM: 12_360 } as RouteSummary }, lake = { name: 'Lake', summary: { line: [8, 47, 8.1, 47], lengthM: 7_600 } as RouteSummary };
        const ride = (route: typeof pass, start: number, to: number) => ({ indoor: { route: routeKey(lineCoordinates(route.summary), route.summary.lengthM), from: 0, to }, summary: { start } }) as RideRecord;
        const first = ride(pass, 1, 6200), other = ride(lake, 2, 7_590), later = ride(pass, 3, 12_355);
        expect(unfinished([first, other], [lake, pass])).toEqual({ ride: first, route: pass, at: 6200 });
        expect(unfinished([first, other, later], [lake, pass])).toBeUndefined();
        expect(unfinished([first], [lake, { ...pass, summary: { ...pass.summary, lengthM: 14_000 } }])).toBeUndefined();
        expect(unfinished([first], [{ ...pass, summary: null }])).toBeUndefined();
    });
});
