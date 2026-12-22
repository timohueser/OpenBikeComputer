import { describe, expect, it, vi } from 'vitest';
import type { Coordinate } from '../geo';
import contract from '../../../../../../planner/search/query/contract.json' with { type: 'json' };
import { searchLine } from './plan';
import { searchPlaces, type SearchContext } from './types';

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

describe('a search of a stretch', () => {
    /** The plan that the request of a search carries. */
    async function sent(plan: SearchContext['plan'], stretch?: [number, number]) {
        let body = '';
        vi.stubGlobal('fetch', async (_: string, init: RequestInit) => { body = init.body as string; return Response.json({}); });
        try {
            await searchPlaces('', { view: [7, 46, 9, 49], plan }, 80, new AbortController().signal, undefined, stretch);
        } finally { vi.unstubAllGlobals(); }
        return JSON.parse(body).plan;
    }

    it('sends the points of the full simplified line around it, and nothing else of the trip', async () => {
        // Out and back over a winding road: a part that is simplified by itself keeps other points.
        const out: Coordinate[] = Array.from({ length: 200 }, (_, i) => [8 + i * .001, 48 + .0004 * Math.sin(i / 3) + .0002 * Math.sin(i * 1.7)]);
        const coordinates = [...out, ...out.slice(0, -1).reverse()], km = coordinates.map((_, i) => i * .08);
        const plan = { hiking: true, coordinates, km, seconds: km.map(at => at * 200), days: [{ number: 1, from: 0, to: km.at(-1)! }],
            points: [{ id: 'a', label: 'Start', coordinate: coordinates[0], kind: 'start' }] };
        const full = await sent(plan), part = await sent(plan, [12.3, 18.7]);
        const first = full.km.indexOf(part.km[0]), last = first + part.km.length;
        expect(part).toEqual({ hiking: true, coordinates: full.coordinates.slice(first, last), km: full.km.slice(first, last), days: [], points: [] });
        expect(part.km.length).toBeLessThan(full.km.length / 2);
        expect([part.km[0] < 12.3, part.km[1] >= 12.3, part.km.at(-2) <= 18.7, part.km.at(-1) > 18.7]).toEqual([true, true, true, true]);
    });
    it('keeps a point beyond an end that lies on a point, and stops at the ends of the route', async () => {
        const plan = { coordinates: [0, 1, 2, 3, 4].map((i): Coordinate => [8 + i * .1, 48 + i % 2 * .1]), km: [0, 10, 20, 30, 40], days: [], points: [] };
        const kept = async (from: number, to: number) => (await sent(plan, [from, to])).km;
        expect([await kept(20, 30), await kept(0, 5), await kept(35, 40.1)]).toEqual([[10, 20, 30, 40], [0, 10], [30, 40]]);
    });
});
