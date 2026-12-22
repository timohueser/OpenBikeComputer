import { describe, expect, it } from 'vitest';
import type { Coordinate } from '../geo';
import contract from '../../../../../../planner/search/query/contract.json' with { type: 'json' };
import { searchLine, searchStretch } from './plan';
import type { SearchContext } from './types';

describe('search line', () => {
    it('drops points close to the kept line and keeps the full-line kilometres and hours', () => {
        // The middle point is about 110 m off the straight start-to-finish line; the others lie on the kept line.
        const line: Coordinate[] = [[8, 48], [8.01, 48.0005], [8.020004, 48.001004], [8.03, 48.0005], [8.04, 48]];
        expect(searchLine(line, [0, 1, 2.0004, 3, 4.0006], [0, 360, 720, 1080, 1440])).toEqual({
            // The last kilometre stays exact, so the last day still ends at the route length.
            coordinates: [[8, 48], [8.02, 48.001], [8.04, 48]], km: [0, 2, 4.0006], hours: [0, .2, .4],
        });
    });
    it('keeps the point where the pace changes on a straight road', () => {
        // 3 km of climbing at 8 km/h, then 3 km of descent at 35 km/h.
        const line: Coordinate[] = Array.from({ length: 7 }, (_, i) => [8 + i * .0134, 48]);
        const seconds = [0, 450, 900, 1350, 1453, 1556, 1659];
        expect(searchLine(line, [0, 1, 2, 3, 4, 5, 6], seconds).km).toEqual([0, 3, 6]);
    });
    it('keeps the kilometres rising when a kept point lies just before the end', () => {
        // A 60 s stop in the last 0.3 m keeps that point; rounding its kilometre up would pass the exact end.
        const line: Coordinate[] = [[8, 48], [8.01, 48], [8.0100039, 48]];
        expect(searchLine(line, [0, .7446, .74489], [0, 100, 160]).km).toEqual([0, .74489, .74489]);
    });
    it('thins a line over the search limit until it fits, and keeps a line at the limit as before', () => {
        // Every other point lies 18 m off the road. Each point is 12 to 18 m off the line of any two kept points around it,
        // so the first tolerance keeps each point and the doubled one none.
        const limit = contract.line_points;
        const line = (n: number): Coordinate[] => Array.from({ length: n }, (_, i) => [8 + i * .0013, 48 + (i % 2) * 18 / 111_195]);
        const km = (n: number) => Array.from({ length: n }, (_, i) => i * .1);
        expect(searchLine(line(limit), km(limit)).coordinates).toHaveLength(limit);
        // The pace changes at each point by 25 s against the mean, so the time tolerance must grow too.
        const seconds = Array.from({ length: limit + 1 }, (_, i) => 30 * i - (i % 2) * 25);
        const thinned = searchLine(line(limit + 1), km(limit + 1), seconds);
        expect(thinned.coordinates.length).toBeLessThanOrEqual(limit);
        expect([thinned.km[0], thinned.km.at(-1)]).toEqual([0, km(limit + 1)[limit]]);
    });
});

describe('search stretch', () => {
    const km = [0, 10, 20, 29.9996, 30, 40, 50, 60];
    const context = { view: [7, 46, 9, 49], startDate: '2027-07-01', plan: { hiking: true, coordinates: km.map((_, i) => [8 + i * .1, 48]), km, seconds: km,
        days: [{ number: 1, from: 0, to: 60 }], points: [{ id: 'a', label: 'Start', coordinate: [8, 48], kind: 'start' }] } } as SearchContext;
    const kept = (from: number, to: number) => searchStretch(context, from, to).plan.km;

    it('keeps a point beyond each end at its kilometre of the full route', () => {
        // Search receives 29.9996 as 30, so that point is not beyond an end at 30.
        expect(kept(30, 40)).toEqual([20, 29.9996, 30, 40, 50]);
        expect([kept(0, 5), kept(55, 60.02), kept(0, 60)]).toEqual([[0, 10], [50, 60], km]);
    });
    it('leaves out the rest of the trip', () => {
        expect(searchStretch(context, 0, 5)).toEqual({ view: context.view, startDate: context.startDate,
            plan: { hiking: true, coordinates: [[8, 48], [8.1, 48]], km: [0, 10], days: [], points: [] } });
    });
});
