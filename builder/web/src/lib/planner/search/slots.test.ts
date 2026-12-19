import { describe, expect, it } from 'vitest';
import { fill, NEAREST, partOf, requestOf, slotsOf, slotWords, stretchOf, stretchWhere, withAct } from './slots';
import type { QueryRequest } from './types';

describe('the slots of the planner search', () => {
    it('retains the exact requested kinds when another filter changes', () => {
        for (const what of [['cafe', 'restaurant'], ['hotel', 'campsite'], ['drinking_water', 'water'], ['cafe', 'bakery', 'atm']]) {
            const slots = slotsOf({ type: 'places', what });
            expect(requestOf(fill(slots, { open: { now: true } }))).toEqual({ type: 'places', what, open: { now: true } });
        }
    });

    it('round trips the original constraints even when the profile cannot draw them', () => {
        const km = (value: number) => ({ value, unit: 'km' });
        const requests: QueryRequest[] = [
            { type: 'place', name: 'Sonne', near: { name: 'Dorf', source: 'n42' } },
            { type: 'places', what: ['restaurant'], cuisine: 'pizza', where: { near: [{ name: 'Dorf', source: 'n42' }] } },
            { type: 'places', what: ['water'], where: { day: 'tomorrow', part: 'end', section: true }, open: { day: 'today' } },
            { type: 'places', what: ['water'], where: { along: { ref: 'end', from: { value: 1.5, unit: 'h' } } } },
            { type: 'places', what: ['water'], where: { day: 2, after: { plan: 'start' }, before: { day: 3 } } },
            { type: 'places', what: ['water'], where: { along: { ref: 'km', at: km(1.234) } }, radius: km(.26) },
            { type: 'places', what: ['water'], where: NEAREST },
            { type: 'places', what: ['water'], where: { scope: 'route', part: 'start' } },
            { type: 'stretches', what: 'climb', min: { value: 300, unit: 'm' }, where: { day: 'today' } },
        ];
        for (const request of requests) expect(requestOf(slotsOf(request))).toEqual(request);
    });

    it('fills each slot that an answer holds a value of, and gives each type of request only the fields that it takes', () => {
        const slots = slotsOf({ type: 'places', what: ['supermarket'], where: { day: 1, part: 'middle' }, radius: { value: 2, unit: 'km' }, open: { now: true } });
        const named = fill(slots, slotsOf({ type: 'place', name: 'Bahnhof', near: { name: 'Teningen' } }));
        expect(named).toEqual({ find: { name: 'Bahnhof' }, where: { near: [{ name: 'Teningen' }] }, radius: undefined, open: { now: true } });
        expect(requestOf(named)).toEqual({ type: 'place', name: 'Bahnhof', near: { name: 'Teningen' } });
        const climbs = fill(slots, slotsOf({ type: 'stretches', what: 'climb', min: { value: 300, unit: 'm' } }));
        expect(requestOf(climbs)).toEqual({ type: 'stretches', what: 'climb', where: { day: 1, part: 'middle' }, min: { value: 300, unit: 'm' } });
        const gap: QueryRequest = { type: 'stretches', what: 'gap:water', where: { day: 2 }, radius: { value: .4, unit: 'km' } };
        expect(requestOf(slotsOf(gap))).toEqual(gap);
        // Sending an overlapping qualifier back must not trigger a wider search.
        expect(slotsOf({ type: 'places', what: ['water'], where: { near: [{ name: 'Teningen' }], part: 'end' } }).where).toEqual({ near: [{ name: 'Teningen' }], part: 'end' });
    });

    it('holds the action of a change of the plan on a kind or a name, and lists its places as "Find" does', () => {
        const route = slotsOf({ type: 'route', to: { kind: 'supermarket' } });
        expect(route).toEqual({ act: 'route', find: { kind: 'supermarket' } });
        expect(slotsOf({ type: 'route', to: { name: 'Konstanz' } })).toEqual({ act: 'route', find: { name: 'Konstanz' } });
        expect(slotsOf({ type: 'add_point', point: { kind: 'water' }, where: { day: 2 } })).toEqual({ act: 'add_point', find: { kind: 'water' }, where: { day: 2 } });
        // A day end is searched at the end of its day.
        const night = slotsOf({ type: 'end_day', day: 2, at: { kind: 'campsite' } });
        expect(night).toMatchObject({ act: 'end_day', endDay: 2 });
        expect(requestOf(night)).toEqual({ type: 'places', what: ['campsite'], where: { day: 2, part: 'end' } });
        // A change that the slots cannot hold fills none: the list shows it as one action row.
        const kept: QueryRequest[] = [{ type: 'route', from: { here: true }, to: { name: 'Konstanz' } }, { type: 'add_point', point: { kind: 'water' }, every: { value: 30, unit: 'km' } },
            { type: 'add_point', point: { name: 'Titisee' }, kind: 'pass' }, { type: 'end_day', day: 1, at: { along: { ref: 'km', at: { value: 40, unit: 'km' } } } },
            { type: 'end_day', day: 'every', at: { kind: 'campsite' } }, { type: 'reverse' }, { type: 'remove_point', point: { name: 'Kandel' } }];
        for (const request of kept) expect(slotsOf(request), request.type).toEqual({});
        // A new thing to find brings its action or none, an area alone keeps the action, and an action leaves out a fact.
        expect(fill(route, slotsOf({ type: 'places', what: ['water'] })).act).toBeUndefined();
        expect(fill(route, { where: { day: 2 } })).toMatchObject({ act: 'route', find: { kind: 'supermarket' } });
        expect(withAct({ find: { fact: 'climb' } }, 'end_day')).toEqual({ act: 'end_day' });
        expect(withAct(route, undefined)).toEqual({ find: { kind: 'supermarket' } });
    });

    it('says the values of each slot in words', () => {
        expect(slotWords(slotsOf({ type: 'places', what: ['drinking_water'], where: { day: 1, part: 'middle' }, open: { weekday: 'sun' } })))
            .toEqual({ find: ['Drinking water'], where: ['Middle of Day 1'], when: ['Open on Sunday'] });
        expect(slotWords(slotsOf({ type: 'stretches', what: 'gap:water', where: { scope: 'route', part: 'end' }, min: { value: 20, unit: 'km' } })))
            .toEqual({ find: ['Longest stretch without water', 'At least 20 km'], where: ['Last section'], when: [] });
    });

    it('gives an area on the route as its stretch: a part is 20 % of it at an end, at most 12 km, and its middle 40 %', () => {
        expect([partOf([0, 100], 'start'), partOf([0, 100], 'end'), partOf([0, 100], 'middle')]).toEqual([[0, 12], [88, 100], [30, 70]]);
        expect([partOf([20, 40], 'start'), partOf([20, 26], 'end')]).toEqual([[20, 24], [24.8, 26]]);
        const plan = { km: [0, 60], days: [{ number: 1, from: 0, to: 30 }, { number: 2, from: 30, to: 60 }] };
        expect([stretchOf({ day: 2, part: 'end' }, plan), stretchOf({ day: 2, part: 'end', section: true }, plan), stretchOf({ scope: 'route' }, plan), stretchOf({ day: 3 }, plan)]).toEqual([undefined, [54, 60], [0, 60], undefined]);
        expect([NEAREST, { scope: 'view' }, { near: [{ name: 'Freiburg' }] }].map(where => stretchOf(where, plan))).toEqual([undefined, undefined, undefined]);
        const slots = { find: { kind: 'water' }, where: { day: 1, part: 'start' } };
        expect(requestOf(slots)?.where).toEqual({ day: 1, part: 'start' });
        expect(requestOf({ ...slots, where: { day: 2 } })?.where).toEqual({ day: 2 });
        expect(slotWords({ where: NEAREST }).where).toEqual(['Ahead of me']);
    });

    it('shows the same half of the selected day in the label and profile', () => {
        const plan = { km: [0, 60], days: [{ number: 2, from: 30, to: 60 }] };
        const first = { day: 2, before: { day: 2, part: 'middle' } }, second = { day: 2, after: first.before };
        expect([stretchOf(first, plan), stretchOf(second, plan)]).toEqual([[30, 45], [45, 60]]);
        expect(slotWords({ where: first }).where).toEqual(['First half of Day 2']);
        expect(slotWords({ where: second }).where).toEqual(['Second half of Day 2']);
    });

    it('keeps a stretch within the route, and sends its ends out to a tenth of a km', () => {
        const plan = { km: [0, 25], days: [] }, along = (from: number, to: number) => ({ along: { ref: 'km', from: { value: from, unit: 'km' }, to: { value: to, unit: 'km' } } });
        // The finish moved: a stretch past the end of the route is cut at it, and one that the route does not reach is none.
        expect([stretchOf(along(20, 38), plan), stretchOf(along(30, 38), plan)]).toEqual([[20, 25], undefined]);
        expect(stretchWhere([1.23, 7.43])).toEqual(along(1.2, 7.5));
        expect(stretchWhere([4.9, 6.1])).toEqual(along(4.9, 6.1));
    });

    it('reads an open stretch and a limit "after" or "before" a point as the server does, and leaves a place to it', () => {
        const plan = { km: [0, 60], days: [{ number: 1, from: 0, to: 30 }, { number: 2, from: 30, to: 60 }] };
        const km = (value: number) => ({ value, unit: 'km' }), mark = (value: number) => ({ along: { ref: 'km', at: km(value) } });
        // "water after km 10" runs to the finish; "before km 20" from the start.
        expect([stretchOf({ after: mark(10) }, plan), stretchOf({ before: mark(20) }, plan)]).toEqual([[10, 60], [0, 20]]);
        expect(stretchOf({ day: 2, along: { ref: 'start', from: km(5), to: km(10) } }, plan)).toEqual([35, 40]);
        expect(stretchOf({ day: 1, along: { ref: 'end', to: km(5) } }, plan)).toEqual([25, 30]);
        expect(stretchOf({ before: { day: 1 } }, plan)).toEqual([0, 30]);
        expect(stretchOf({ along: { ref: 'start', from: km(10) } }, plan)).toEqual([10, 60]);
        expect([stretchOf({ day: 2, after: mark(40) }, plan), stretchOf({ after: { day: 1 } }, plan)]).toEqual([[40, 60], [30, 60]]);
        expect([stretchOf({ after: { name: 'Titisee' } }, plan), stretchOf({ along: { ref: 'km', from: { value: 2, unit: 'h' } } }, plan)]).toEqual([undefined, undefined]);
    });
});
