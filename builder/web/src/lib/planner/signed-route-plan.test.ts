import { readFileSync } from 'node:fs';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { dayStage, planView, emptyTrip, orderedRoutePoints, startLoopHere } from './editor';
import { LegCache } from './route-legs';
import { decodeCoordinates } from './route-answer';
import { calculateLine } from './routing';
import { joinedPlan, planTrip, routeBase, stageTrip, stretchPlan, type StretchPart } from './signed-route-plan';
import { routePlan, type RouteRecord } from './signed-routes';
import { isTrip } from './trip-validation';

const routes: RouteRecord[] = JSON.parse(readFileSync(new URL('../../../../../specs/vectors/signed-routes.json', import.meta.url), 'utf8')).routes;
const record = (id: number) => routes.find(route => route.id === id)!;
const line = (id: number) => decodeCoordinates(record(id).line_udeg);
const base = () => ({ ...emptyTrip(), bike: 'hiking' as const, preset: 'Balanced' });

afterEach(() => vi.unstubAllGlobals());

describe('signed route plans', () => {
    it('keeps a lollipop loop turning back at its own start after "Start the loop here"', () => {
        const lollipop = { ...record(103), turnarounds: [0] };
        expect(routePlan(lollipop).turnarounds).toEqual([0]);
        expect(routePlan({ ...record(102), turnarounds: [0, 2] }).turnarounds).toEqual([2]);
        const trip = planTrip(base(), routePlan(lollipop), true);
        const start = trip.points.find(point => point.kind === 'start')!;
        expect(start.turnaround).toBe(true);
        const moved = startLoopHere(trip, orderedRoutePoints(trip)[2].id, line(103)[4]);
        const order = orderedRoutePoints(moved);
        expect(order.slice(1, -1).find(point => point.id === start.id)).toMatchObject({ kind: 'via', turnaround: true });
    });

    it('chooses the skill preset that the hardest grade of a route needs', () => {
        const preset = (kind: RouteRecord['kind'], hardest?: number) => routeBase({ ...record(103), kind, hardest }, base()).preset;
        expect([preset('hiking'), preset('foot', 1), preset('hiking', 2), preset('mtb', 2), preset('mtb', 3), preset('bicycle', 5)])
            .toEqual(['Balanced', 'Balanced', 'Alpine', 'Balanced', 'Technical', 'Balanced']);
        expect(routeBase({ ...record(103), kind: 'bicycle' }, { ...base(), bike: 'gravel', pace: 'fast' }).pace).toBe('fast');
        // A signed route opens as a one-day route, also while a multi-day trip is open.
        expect(routeBase(record(103), { ...base(), mode: 'trip', days: 4 }).mode).toBe('route');
    });

    it('joins the stages of a long route at their shared ends', () => {
        const [first, second] = [routePlan(record(402)), routePlan(record(403))];
        expect(joinedPlan([first, second])).toEqual({ points: [...first.points, ...second.points.slice(1)], turnarounds: [] });
        const turning = { ...second, turnarounds: [2] };
        expect(joinedPlan([first, turning]).turnarounds).toEqual([5]);
    });

    it('builds a loop plan from the own start of the route with its shaping points', () => {
        const plan = routePlan(record(103));
        const trip = planTrip(base(), plan, true);
        expect(trip.loop).toBe(true);
        expect(orderedRoutePoints(trip).map(point => [point.kind, point.coordinate])).toEqual(
            plan.points.map((coordinate, i) => [i === 0 || i === plan.points.length - 1 ? 'start' : 'via', coordinate]));
        expect(isTrip(trip)).toBe(true);
    });

    it('sends the turnarounds of a one-way plan with its route request', async () => {
        const plan = routePlan(record(106));
        const trip = planTrip(base(), plan, false);
        expect(orderedRoutePoints(trip).map(point => [point.kind, point.coordinate])).toEqual(
            plan.points.map((coordinate, i) => [i === 0 ? 'start' : i === plan.points.length - 1 ? 'finish' : 'via', coordinate]));
        expect(isTrip(trip)).toBe(true);
        const udeg = plan.points.flatMap(([lon, lat], i) => i ? [Math.round((lon - plan.points[i - 1][0]) * 1e6), Math.round((lat - plan.points[i - 1][1]) * 1e6)]
            : [Math.round(lon * 1e6), Math.round(lat * 1e6)]);
        const totals = { distance_m: 1, ascent_m: 0, seconds: 1, surface_m: [0, 1, 0, 0, 0, 0], unknown_elevation_m: 0, pushing_m: 0 };
        const answer = { package: 'test', profile: 'hiking', coordinates_udeg: udeg, elevation_dm: plan.points.map(() => 0),
            elapsed_s: plan.points.map(() => 1), edges: {}, totals, snap_truncated: false,
            legs: plan.points.slice(1).map((_, i) => ({ from_index: i, to_index: i + 1, start: `${i}`, end: `${i + 1}`, totals })) };
        const fetch = vi.fn().mockResolvedValue({ ok: true, json: async () => ({ routes: [answer] }) });
        vi.stubGlobal('fetch', fetch);
        await calculateLine(trip, new AbortController().signal, new LegCache());
        expect(JSON.parse(fetch.mock.calls[0][1].body)).toMatchObject({ points: plan.points, turnarounds: plan.turnarounds });
    });
});

describe('trips from stages', () => {
    const part = (stage: number, from: number, to: number): StretchPart => ({
        part: { stage, id: stage, end_m: 1000 * stage },
        record: { ...record(402), loop: false, line_udeg: [from * 1e6, 0, (to - from) * 1e6, 0], via: [], turnarounds: [] },
    });
    const tripFor = (parts: StretchPart[], reverse = false, loop = false) => {
        const { plan, ends } = stretchPlan(parts, reverse, loop);
        const trip = stageTrip(base(), plan, ends, loop, at => at[0] === 1 ? 'Town' : undefined);
        expect(isTrip(trip)).toBe(true);
        return trip;
    };
    const labels = (trip: ReturnType<typeof tripFor>) => planView(trip, undefined).days.map(day => dayStage(trip, day));

    it('joins shared boundaries, preserves both vertices of a gap, and reverses stage turnarounds', () => {
        const a = part(5, 0, 1), b = part(6, 2, 1), c = part(7, 3, 4);
        b.part.backwards = true;
        a.record = { ...a.record!, line_udeg: [0, 0, 250000, 0, 250000, 0, 500000, 0], via: [1, 2], turnarounds: [1] };
        const forward = tripFor([a, b, c]);
        expect(labels(forward)).toEqual([5, 6, 7]);
        expect(forward.points.filter(p => p.kind === 'night').map(p => [p.coordinate[0], p.label])).toEqual([[1, 'Town'], [2, 'Overnight spot']]);
        const back = tripFor([c, b, a], true);
        expect(labels(back)).toEqual([7, 6, 5]);
        expect(back.points.map(p => p.coordinate[0])).toEqual([4, 3, 2, 1, .5, .25, 0]);
        expect(back.points.find(p => p.turnaround)?.coordinate).toEqual([.25, 0]);
    });

    it('makes the start of a rotated full circuit the finish of its last stage', () => {
        const loop = tripFor([part(3, 2, 0), part(1, 0, 1), part(2, 1, 2)], false, true);
        expect(labels(loop)).toEqual([3, 1, 2]);
        expect(orderedRoutePoints(loop).map(p => p.coordinate[0])).toEqual([2, 0, 1, 2]);
        expect(loop.points.filter(p => p.kind === 'start')).toHaveLength(1);
    });

    it('keeps the night numbers through a run of missing parts', () => {
        const gap = (n: number): StretchPart => ({ part: { id: n, stage: n, end_m: n * 1000, missing: true } });
        const pieces = [part(1, 0, 1), gap(2), gap(3), gap(4), part(5, 4, 5)];
        pieces[1].part.end_udeg = [2000000, 0];
        const trip = tripFor(pieces);
        expect(trip.points.map(p => [p.coordinate[0], p.night])).toEqual([[0, undefined], [1, 1], [2, 2], [4, 4], [5, undefined]]);
        expect(labels(trip)).toEqual([1, 2, undefined, undefined, 5]);
    });

    it('guesses days only for unnumbered sections and joins a cut within a stage in either direction', () => {
        const a = part(5, 0, 1), b = part(5, 1, 2);
        a.part.cut = true;
        expect(tripFor([a])).toMatchObject({ days: 1, daysSet: true });
        expect(labels(tripFor([a, b]))).toEqual([5]);
        expect(labels(tripFor([b, a], true))).toEqual([5]);
        delete a.part.stage;
        delete b.part.stage;
        const trip = tripFor([a, b]);
        expect(trip.mode).toBe('trip');
        expect(trip.daysSet).toBeUndefined();
        expect(trip.points.some(p => p.kind === 'night')).toBe(false);
    });
});
