import { afterEach, describe, expect, it, vi } from 'vitest';
import { dayStage, joinDays, splitDay, releaseNight, reverseTrip, repartitionDays, closeLoop, isThereAndBack, loopTrip, oneWay, startLoopHere, thereAndBack, emptyTrip, setEndpoint, removeRoutePoint, maxRidingDays, reorderPoint, addClickedPoint, addPointNear, dayStops, guessDays, guessedTrip, insertPoint, nightOrderConflicts, orderedRoutePoints, overnightWindow, pinNight, pinNights, planTitle, planView, replacePoint, routeLegsAround, dragPointOut, fewerDays, multiDay, routeToTrip, setDrawnLeg, setDays, setLegMode, setSplit, spotNights, visitNumbers, waypointLabel, type RoutePoint, type Trip } from './editor';
import { coordinateAt, kilometres, type Coordinate } from './geo';
import { calculateLine, type RoutingLine } from './routing';
import { LegCache } from './route-legs';
import { importedTrip } from './gpx-import';
import { routeService } from '../../../test-support/planner/route-service';
import { isTrip } from './trip-validation';
import { testLine, testTrip } from '../../../test-support/planner/trip';

// The view of a trip along its calculated line, and positions along the line of the test trip.
const view = (trip: Trip) => planView(trip, testLine(trip));
const meridian = view(testTrip()).coordinates;
const along = (fraction: number) => coordinateAt(meridian, fraction);
// A pinned night on the calculated line of the trip.
const pin = (trip: Trip, night: number, coordinate: Coordinate, label: string) => pinNight(trip, testLine(trip), night, coordinate, label);
describe('overnight edits', () => {
    it('keeps the incoming leg when replacing an overnight or converting a visit', () => {
        const drawing: Coordinate[] = [[7.3, 47.7], [7.1, 47.6]];
        const pinned = setDrawnLeg(pin(testTrip(), 1, along(.4), 'Old camp'), 'night-1', drawing);
        const replaced = pinNight(pinned, undefined, 1, along(.45), 'New camp');
        expect(replaced.points.find(point => point.id === 'night-1')).toMatchObject({ leg: 'drawn', drawn: drawing, label: 'New camp' });
        const visit: RoutePoint = { id: 'visit', kind: 'waypoint', label: 'Visit', coordinate: along(.2) };
        const shaped = setDrawnLeg(addClickedPoint(pinned, testLine(pinned), visit), 'visit', drawing);
        const converted = pinNight(shaped, undefined, 1, visit.coordinate, 'Camp', visit.id);
        expect(converted.points.some(point => point.id === visit.id)).toBe(false);
        expect(converted.points.filter(point => point.kind === 'night')).toHaveLength(1);
        expect(converted.points.find(point => point.id === 'night-1')).toMatchObject({ leg: 'drawn', drawn: drawing });
        expect(orderedRoutePoints(converted).map(point => point.id)).toEqual(['start', 'night-1', 'finish']);
        const straight = setLegMode(converted, 'night-1', 'straight');
        expect(pinNight(straight, undefined, 1, along(.4), 'Other camp').points.find(point => point.id === 'night-1')?.leg).toBe('straight');
    });

    it('pins several nights on one line, each in the leg it lies in', () => {
        const trip: Trip = { ...testTrip(), days: 4, routeOrder: ['via'],
            points: [...testTrip().points, { id: 'via', kind: 'via', label: 'Bern', coordinate: along(.5) }] };
        const camps = [[1, .3], [2, .6], [3, .8]].map(([night, at]) => ({ night, coordinate: along(at), label: `Camp ${night}`, place: { placeKind: 'campsite', placeId: `n${night}` } }));
        const pinned = pinNights(trip, testLine(trip), camps);
        expect(orderedRoutePoints(pinned).map(point => point.id)).toEqual(['start', 'night-1', 'via', 'night-2', 'night-3', 'finish']);
        expect(pinned.points.filter(point => point.kind === 'night').map(point => point.placeKind)).toEqual(['campsite', 'campsite', 'campsite']);
        expect(pinned.points.filter(point => point.kind === 'night').map(point => point.placeId).sort()).toEqual(['n1', 'n2', 'n3']);
        // A spot without a place replaces the campsite's details too.
        expect(pinNight(pinned, undefined, 1, along(.31), 'Meadow', undefined, {}).points.find(point => point.id === 'night-1')?.placeId).toBeUndefined();
    });

    it('adds a riding day for a final overnight without exceeding the shared limit', () => {
        const initial = testTrip();
        const extended = pinNight(initial, undefined, initial.days, along(.9), 'Last night');
        expect(extended.days).toBe(initial.days + 1);
        const longest = setDays(initial, maxRidingDays);
        expect(pinNight(longest, undefined, maxRidingDays, along(.9), 'Too late')).toBe(longest);
        expect(pinNight(longest, undefined, maxRidingDays - 1, along(.9), 'Last valid night').days).toBe(maxRidingDays);
    });
});

describe('planner commitments', () => {
    it('reports crossed overnight choices without changing their day assignments', () => {
        const first = pin(testTrip(), 1, along(.8), 'Night one');
        const crossed = pin(first, 2, along(.3), 'Night two');
        expect(orderedRoutePoints(crossed).map(p => p.id)).toEqual(['start', 'night-2', 'night-1', 'finish']);
        expect(crossed.points.find(p => p.label === 'Night one')?.night).toBe(1);
        expect(nightOrderConflicts(crossed, testLine(crossed))).toHaveLength(1);
    });

    it('keeps the highest pinned night when the requested count is smaller', () => {
        const pinned = pinNight(testTrip(), undefined, 4, along(.8), 'Fourth night');
        const updated = setDays(pinned, 2);
        expect(updated.days).toBe(5);
        expect(planView(pinned, undefined).days).toHaveLength(5);
        expect(updated.points.find(p => p.night === 4)?.label).toBe('Fourth night');
    });

});

describe('overnight suggestions', () => {
    it('balances between fixed nights while ignoring its own pin as an anchor', () => {
        let trip: Trip = { ...testTrip(), days: 4 };
        trip = pin(trip, 1, along(.2), 'Keep first night');
        trip = pin(trip, 2, along(.3), 'Move this night');
        trip = pin(trip, 3, along(.8), 'Keep third night');
        const snapshot = structuredClone(trip);
        const window = overnightWindow(trip, testLine(trip), 2);
        expect(window.center).toBeCloseTo(.5, 4);
        expect(window.from).toBeCloseTo(.44, 4);
        expect(window.to).toBeCloseTo(.56, 4);
        expect(trip).toEqual(snapshot);
    });
});

describe('nights between days', () => {
    const via = (id: string, at: number): RoutePoint => ({ id, kind: 'via', label: id, coordinate: along(at) });
    const shaped = (): Trip => ({ ...testTrip(), points: [...testTrip().points, via('a', .5), via('b', .6)], routeOrder: ['a', 'b'] });

    it('moves a kept night forward across a shaping point', () => {
        const kept = pin(shaped(), 1, along(.3), 'Olten');
        expect(orderedRoutePoints(pinNight(kept, testLine(kept), 1, along(.55), 'Bern')).map(p => p.label)).toEqual(['Basel', 'a', 'Bern', 'b', 'Thun']);
    });

    it('makes a kept or moved night a suggestion again', () => {
        const first = pin(shaped(), 1, along(.3), 'Olten'), trip = setSplit(first, testLine(first), 2, .7);
        const released = releaseNight(trip, 1);
        expect(released.points.map(p => p.id)).not.toContain('night-1');
        expect(released.routeOrder).toEqual(['a', 'b']);
        expect(released.splits).toEqual({ 2: .7 });
        expect(view(released).days[0]).toMatchObject({ pinned: undefined, split: false });
        expect(view(releaseNight(released, 2)).days[1].split).toBe(false);
    });
});

describe('planning modes', () => {
    it('steps down one day, and at the lowest count makes a route that keeps its days and nights', () => {
        expect(fewerDays(setDays(testTrip(), 4))).toMatchObject({ mode: 'trip', days: 3 });
        expect(fewerDays(testTrip())).toMatchObject({ mode: 'trip', days: 2 });
        expect(fewerDays({ ...testTrip(), days: 2 })).toMatchObject({ mode: 'route', days: 2 });
        const trip = pin(setDays(testTrip(), 4), 3, along(.7), 'Camp');
        const single = fewerDays(trip);
        expect(single).toEqual({ ...trip, mode: 'route' });
        expect(view(single).coordinates).toEqual(view(trip).coordinates);
        expect(view(single).days).toHaveLength(1);
        expect(view(single).days[0].distance).toBeCloseTo(view(trip).total);
        expect(routeToTrip(single, testLine(single))).toEqual(trip);
    });

    it('never changes the type with a guess', () => {
        const short: Trip = { ...testTrip(), mode: 'route', daysSet: undefined };
        expect(guessDays(short, testLine(short))).toBe(1);
        expect(routeToTrip(short, testLine(short))).toMatchObject({ mode: 'trip', days: 2 });
        expect(guessedTrip({ ...short, days: 5 }, testLine(short)).days).toBe(5);
        const oneDay: Trip = { ...short, mode: 'trip', days: 1 };
        expect(multiDay(oneDay)).toBe(false);
        expect(guessedTrip(oneDay, testLine(oneDay))).toBe(oneDay);
    });

    it('guesses the day count from the riding time until the rider sets it', () => {
        const riding = (trip: Trip, hours: number): RoutingLine => {
            const line = testLine(trip);
            return { ...line, elapsed: line.elapsed.map(s => s * hours * 3600 / line.seconds), seconds: hours * 3600 };
        };
        const withVisit = (trip: Trip): Trip => ({ ...trip, routeOrder: ['visit'], points: [...trip.points, { id: 'visit', kind: 'waypoint', label: 'Visit', coordinate: [7.9, 47.2] }] });
        const route = guessedTrip({ ...testTrip(), daysSet: undefined }, riding(testTrip(), 25));
        expect(route.days).toBe(4);
        expect(guessedTrip(withVisit(route), riding(withVisit(route), 28)).days).toBe(4);
        const set = setDays(route, 5);
        expect(guessedTrip(withVisit(set), riding(withVisit(set), 40)).days).toBe(5);
        expect(guessedTrip(route, undefined)).toBe(route);
        const kept = pinNight(route, undefined, 5, along(.9), 'Hut');
        expect(guessedTrip(kept, riding(kept, 25)).days).toBe(6);
        expect(routeToTrip({ ...route, mode: 'route' }, riding(route, 40))).toMatchObject({ mode: 'trip', days: 6 });
    });

    it('rides at the pace of the plan, which moves the guessed days but no day that the rider fixed', () => {
        const route: Trip = { ...testTrip(), daysSet: undefined };
        const line = testLine(route), fast: Trip = { ...route, pace: 'fast' };
        const hours = line.seconds / 3600;
        expect(planView(route, line).summary.hours).toBe(hours);
        expect(planView(fast, line).summary.hours).toBeCloseTo(hours * 19 / 27);
        expect(planView({ ...route, bike: 'mtb' }, line).summary.hours).toBe(hours);
        expect(planView({ ...route, bike: 'road' }, line).summary.hours).toBeCloseTo(hours * 19 / 25);
        const long = { ...line, elapsed: line.elapsed.map(s => s * 25 / hours), seconds: 25 * 3600 };
        expect([route, fast, { ...route, bike: 'road' as const }].map(trip => guessedTrip(trip, long).days)).toEqual([4, 3, 3]);
        expect(guessedTrip(setDays(fast, 4), long).days).toBe(4);
        const kept = pinNight({ ...route, days: 4 }, long, 1, along(.3), 'Hut'), keptLine = testLine(kept);
        const faster = guessedTrip({ ...kept, pace: 'fast' }, { ...keptLine, elapsed: keptLine.elapsed.map(s => s * 25 / hours), seconds: 25 * 3600 });
        expect(faster.days).toBe(3);
        expect(faster.points.find(p => p.id === 'night-1')?.coordinate).toEqual(along(.3));
    });
});

describe('day count', () => {
    it('keeps the kept nights and drops what lies past the last night', () => {
        const kept = pinNight({ ...testTrip(), days: 5 }, undefined, 2, along(.4), 'Hut');
        const trip: Trip = { ...kept, splits: { 1: .2, 3: .6, 4: .8 }, nightStay: { 1: ['camp'], 3: ['hut'] } };
        const fewer = setDays(trip, 3);
        expect(fewer).toMatchObject({ days: 3, daysSet: true, points: trip.points });
        expect([fewer.splits, fewer.nightStay]).toEqual([{ 1: .2 }, { 1: ['camp'] }]);
    });
});

describe('single-route stop order', () => {
    it('reorders destinations while retaining shapes and drawings only on unchanged legs', () => {
        const points = ['start','shape-a','a','shape-b','b','shape-c','c','d','shape-finish','finish'].map((id, i) => ({
            id, label: id, kind: id.startsWith('shape') ? 'via' as const : id === 'start' ? 'start' as const : id === 'finish' ? 'finish' as const : 'waypoint' as const,
            coordinate: [7 + i * .001, 48] as Coordinate,
            ...(id === 'd' || id === 'finish' ? {leg: 'drawn' as const, drawn: [[7.1,48.1] as Coordinate]} : {}),
        }));
        const trip: Trip = {...emptyTrip(),points,routeOrder:points.slice(1, -1).map(point => point.id)};
        const changed = reorderPoint(trip,'b',1);
        expect(orderedRoutePoints(changed).map(point => point.id)).toEqual(['start','shape-a','a','c','b','d','shape-finish','finish']);
        expect(changed.points.find(point => point.id === 'd')?.drawn).toBeUndefined();
        expect(changed.points.find(point => point.id === 'finish')?.drawn).toEqual(points.at(-1)!.drawn);
        expect(reorderPoint(trip,'shape-b',1)).toBe(trip);
    });
    it('moves a stop across multiple positions without moving places', () => {
        const initial = testTrip();
        const trip: Trip = { ...initial, routeOrder: ['stop-0', 'stop-1', 'stop-2'], points: [...initial.points, ...[.2, .4, .6].map((fraction, index) => ({
            id: `stop-${index}`, label: `Stop ${index}`, kind: 'waypoint' as const, coordinate: along(fraction),
        }))] };
        const moved = reorderPoint(trip, 'stop-0', 2);
        expect(planView(moved, undefined).stops.map(stop => stop.point.id)).toEqual(['start', 'stop-1', 'stop-2', 'stop-0', 'finish']);
        expect(moved.points).toEqual(trip.points);
        expect(planView(reorderPoint(moved, 'stop-0', -2), undefined).stops.map(stop => stop.point.id)).toEqual(['start', 'stop-0', 'stop-1', 'stop-2', 'finish']);
        expect(reorderPoint(trip, 'stop-0', -2)).toBe(trip);
        expect(reorderPoint(trip, 'finish', 1)).toBe(trip);
    });

    it('makes a point moved to an end that end, and the end it replaces a visit with the next free number', () => {
        const point = (id: string, kind: RoutePoint['kind'], lon: number, label: string, autoLabel?: true): RoutePoint => ({ id, kind, label, autoLabel, coordinate: [lon, 48] });
        const trip: Trip = { ...emptyTrip(), routeOrder: ['cafe', 'w2'], points: [point('start', 'start', 8, 'Start', true),
            point('cafe', 'waypoint', 8.1, 'Café'), point('w2', 'waypoint', 8.2, 'Waypoint 2', true),
            { ...point('finish', 'finish', 8.3, 'Titisee', true), leg: 'drawn', drawn: [[8.25, 48.1]] }] };
        const first = reorderPoint(trip, 'cafe', -1);
        expect(orderedRoutePoints(first).map(p => [p.id, p.kind, p.label])).toEqual([
            ['cafe', 'start', 'Café'], ['start', 'waypoint', 'Waypoint 3'], ['w2', 'waypoint', 'Waypoint 2'], ['finish', 'finish', 'Titisee']]);
        const last = reorderPoint(trip, 'w2', 1);
        expect(orderedRoutePoints(last).map(p => [p.id, p.kind, p.label])).toEqual([
            ['start', 'start', 'Start'], ['cafe', 'waypoint', 'Café'], ['finish', 'waypoint', 'Titisee'], ['w2', 'finish', 'Finish']]);
        // The leg into the old finish no longer joins the same two points.
        expect(last.points.find(p => p.id === 'finish')?.drawn).toBeUndefined();
        const nights = { ...trip, points: [...trip.points, { ...point('night-1', 'night', 8.15, 'Hut'), night: 1 }], routeOrder: ['cafe', 'night-1', 'w2'] };
        expect(reorderPoint(nights, 'cafe', -1)).toBe(nights);
    });

    it('numbers waypoints one past the highest number', () => {
        const named = (label: string): RoutePoint => ({ id: label, kind: 'waypoint', label, coordinate: [8, 48] });
        expect(waypointLabel([])).toBe('Waypoint 1');
        expect(waypointLabel(['Waypoint 1', 'Waypoint 3', 'Café', 'Waypoint 12b'].map(named))).toBe('Waypoint 4');
    });
});

describe('ordered overnight occurrences', () => {
    it('uses the planned visit occurrence on a backtracking route and reports reversed nights', () => {
        const pinned = pin(pin(testTrip(), 1, along(.3), 'First night'), 2, along(.7), 'Second night');
        const reversed = reorderPoint(pinned, 'night-1', 1);
        const stops = view(reversed).stops;
        const total = stops.at(-1)!.distance;
        const first = stops.find(s => s.point.id === 'night-1')!.distance;
        const second = stops.find(s => s.point.id === 'night-2')!.distance;
        expect(first).toBeGreaterThan(second);
        expect(view(reversed).days[0].to).toBeCloseTo(first / total);
        expect(view(reversed).days[1].to).toBeCloseTo(second / total);
        expect(nightOrderConflicts(reversed, testLine(reversed))).toHaveLength(1);
        expect(overnightWindow(reversed, testLine(reversed), 2).center).toBeGreaterThan(first / total);
    });
});

describe('visit numbers', () => {
    const point = (id: string, kind: RoutePoint['kind'], extra: Partial<RoutePoint> = {}): RoutePoint => ({ id, kind, label: id, coordinate: [8, 48], ...extra });
    const route = [point('s', 'start'), point('a', 'waypoint'), point('v', 'via'), point('p', 'pass'), point('n', 'night', { night: 1 }),
        point('t', 'waypoint', { turnaround: true }), point('b', 'waypoint'), point('f', 'finish')];

    it('counts the visits in route order, and a night only in a route of one day', () => {
        expect([...visitNumbers(route, true)]).toEqual([['a', 1], ['b', 2]]);
        expect([...visitNumbers(route, false)]).toEqual([['a', 1], ['n', 2], ['b', 3]]);
    });

    it('goes by the place in the route, so a start that is dragged off its end is a visit', () => {
        expect([...visitNumbers([route[1], route[0], route[7]], false)]).toEqual([['s', 1]]);
    });
});

describe('provisional day ends', () => {
    // A four-day trip with day end `night` dragged to `progress`.
    const split = (night: number, progress: number) => {
        const trip = { ...testTrip(), days: 4 };
        return setSplit(trip, testLine(trip), night, progress);
    };
    it('divides the riding time evenly, so a slow half holds more of the day than its distance', () => {
        const trip = { ...testTrip(), days: 2 }, line = testLine(trip), km = view(trip).total;
        // The first half takes twice as long per kilometre, so half of the riding time is done at 3/8 of the distance.
        const slow: RoutingLine = { ...line, coordinates: [line.coordinates[0], along(.5), line.coordinates[1]], elevation: [null, null, null],
            elapsed: [0, km * 240, km * 360], seconds: km * 360 };
        expect(planView(trip, slow).days[0].to).toBeCloseTo(.375, 6);
        expect(overnightWindow(trip, slow, 1).center).toBeCloseTo(.375, 6);
    });

    it('holds a dragged day end while the free nights re-balance around it', () => {
        const trip = split(2, .7);
        const days = view(trip).days;
        expect(days.map(d => d.to)).toEqual([expect.closeTo(.35, 9), .7, expect.closeTo(.85, 9), 1]);
        expect(days.map(d => !!d.split)).toEqual([false, true, false, false]);
        const pinned = pin(trip, 1, along(.2), 'Camp');
        expect(view(pinned).days[1].to).toBe(.7);
        expect(overnightWindow(pinned, testLine(pinned), 3).center).toBeCloseTo(.85, 9);
    });

    it('never moves a day end past its neighbours and keeps a day of 1 km beside them', () => {
        const trip = split(2, .7);
        const squeezedAfter = view(setSplit(trip, testLine(trip), 3, .1)).days;
        expect(squeezedAfter[1].to).toBe(.7);
        expect(squeezedAfter[2].distance).toBeCloseTo(1, 6);
        const squeezedBefore = view(setSplit(trip, testLine(trip), 1, .95)).days;
        expect(squeezedBefore[1].to).toBe(.7);
        expect(squeezedBefore[1].distance).toBeCloseTo(1, 6);
    });

    it('drops a dragged split that a pinned night leaves no day for', () => {
        const days = view(pin(split(2, .7), 1, along(.8), 'Late camp')).days;
        expect(days.map(d => d.to)).toEqual([expect.closeTo(.8, 4), expect.closeTo(.8 + .2 / 3, 4), expect.closeTo(.8 + .4 / 3, 4), 1]);
        expect(days.every(d => d.distance > 1)).toBe(true);
        expect(days[1].split).toBe(false);
    });

    it('lets a spot end the day it lies in or the day before, and never the last day', () => {
        const days = [{ to: .35 }, { to: .7 }, { to: .85 }, { to: 1 }];
        expect([0, .5, .7, .8, .9].map(progress => spotNights(days, progress))).toEqual([[1], [1, 2], [1, 2], [2, 3], [3]]);
    });

    it('clears a split when its night is pinned or the trip no longer has it', () => {
        const first = split(1, .1), trip = setSplit(first, testLine(first), 2, .7);
        const pinned = pin(trip, 2, along(.6), 'Inn');
        expect(pinned.splits).toEqual({ 1: .1 });
        expect(view(pinned).days[1].split).toBe(false);
        expect(setDays(trip, 4).splits).toEqual(trip.splits);
        expect(setDays(trip, 2).splits).toEqual({ 1: .1 });
    });
});

describe('legs', () => {
    const visit = (fraction: number): RoutePoint => ({ id: 'visit', kind: 'waypoint', label: 'Visit', coordinate: along(fraction) });
    const withVisit = (trip: Trip): Trip => ({ ...trip, points: [...trip.points, visit(.5)], routeOrder: ['visit'] });

    it('inserts a point into one leg and keeps the other points in order', () => {
        const trip = setLegMode(withVisit(testTrip()), 'visit', 'straight');
        const between = along(.25);
        const inserted = insertPoint(trip, 'visit', between);
        const order = orderedRoutePoints(inserted);
        expect(order.map(p => p.id)).toEqual(['start', order[1].id, 'visit', 'finish']);
        expect(order[1]).toMatchObject({ kind: 'via', coordinate: between, leg: 'straight' });
    });

    it('adds a clicked point at the end of a single route and a pinned night in its nearest leg', () => {
        const appended = addClickedPoint(withVisit({ ...testTrip(), mode: 'route' }), undefined, { ...visit(.1), id: 'early' });
        expect(orderedRoutePoints(appended).map(p => p.id)).toEqual(['start', 'visit', 'early', 'finish']);
        const pinned = pin(appended, 1, along(.3), 'Camp');
        expect(orderedRoutePoints(pinned).map(p => p.id)).toEqual(['start', 'night-1', 'visit', 'early', 'finish']);
        const oneDay = addClickedPoint(withVisit({ ...testTrip(), days: 1 }), undefined, { ...visit(.1), id: 'early' });
        expect(orderedRoutePoints(oneDay).map(p => p.id)).toEqual(['start', 'visit', 'early', 'finish']);
    });

    it('adds a point behind the start to the first leg', () => {
        const points = (['start', 'visit', 'finish'] as const).map((id, i): RoutePoint => ({ id, label: id, kind: id === 'visit' ? 'waypoint' : id,
            coordinate: [8 + i * .1, 48] }));
        const trip: Trip = { ...emptyTrip(), points, routeOrder: ['visit'] };
        const cafe: RoutePoint = { id: 'cafe', kind: 'waypoint', label: 'Café', coordinate: [7.95, 48] };
        expect(orderedRoutePoints(addPointNear(trip, testLine(trip), cafe)).map(p => p.id)).toEqual(['start', 'cafe', 'visit', 'finish']);
    });

    it('keeps a visit added before a pinned night inside that night\'s day', () => {
        const pinned = pin(testTrip(), 1, along(.4), 'Camp');
        const nightKm = (trip: Trip) => view(trip).stops.find(stop => stop.point.id === 'night-1')!.distance;
        const dayEndKm = (trip: Trip) => view(trip).days[0].to * view(trip).total;
        expect(dayEndKm(pinned)).toBeCloseTo(nightKm(pinned), 9);
        const added = addClickedPoint(pinned, testLine(pinned), visit(.2));
        expect(orderedRoutePoints(added).map(p => p.id)).toEqual(['start', 'visit', 'night-1', 'finish']);
        expect(nightKm(added)).toBeCloseTo(nightKm(pinned), 6);
        expect(dayEndKm(added)).toBeCloseTo(nightKm(added), 9);
        const [first] = dayStops(added, testLine(added), view(added).days[0]);
        expect(first.point.id).toBe('visit');
        expect(first.km).toBeCloseTo(view(added).stops[1].distance, 9);
        expect(dayStops(added, testLine(added), view(added).days[1])).toEqual([]);
    });

    it('splits a drawn leg where a pinned night joins it and keeps every drawn vertex', () => {
        const drawn = setDrawnLeg(testTrip(), 'finish', [[7.2, 47.7], [6.8, 47.7], [6.4, 47.5]]);
        const pinned = pinNight(drawn, undefined, 1, [6.8, 47.69], 'Camp');
        expect(orderedRoutePoints(pinned).map(p => p.drawn)).toEqual([undefined, [[7.2, 47.7], [6.8, 47.7]], [[6.4, 47.5]]]);
    });

    it('adds a point on a drawn line without changing the line, and a drag routes only the legs beside it', () => {
        const sketch: Coordinate[] = [[7.4, 47.6], [7.0, 47.6], [6.6, 47.4]];
        const drawn = setDrawnLeg(testTrip(), 'finish', sketch);
        const before = view(drawn).coordinates;
        const on: Coordinate = [7.2, 47.6];
        const split = insertPoint(drawn, 'finish', on);
        expect(view(split).coordinates).toEqual([...before.slice(0, 2), on, ...before.slice(2)]);
        const added = orderedRoutePoints(split)[1];
        const again = insertPoint(split, 'finish', [6.8, 47.5]);
        const middle = orderedRoutePoints(again)[2];
        const moved = routeLegsAround(again, middle.id);
        expect(orderedRoutePoints(moved).map(point => point.leg)).toEqual([undefined, 'drawn', undefined, undefined]);
        expect(moved.points.find(point => point.id === added.id)!.drawn).toEqual([sketch[0]]);
        expect(orderedRoutePoints(dragPointOut(drawn, 'finish', [7.2, 47.65])).map(point => point.leg)).toEqual([undefined, undefined, undefined]);
    });

    it('puts a marker that becomes a route point in its nearest leg, and takes a route point that becomes a marker out of the route', () => {
        // A kept line: one drawn leg holds the whole line.
        const sketch: Coordinate[] = [[7.7, 47.4], [7.5, 47.1]];
        const marker: RoutePoint = { id: 'spring', kind: 'marker', label: 'Spring', coordinate: [7.6, 47.25] };
        const kept = setDrawnLeg(testTrip(), 'finish', sketch);
        const marked = { ...kept, points: [...kept.points, marker] };
        const visit = replacePoint(marked, testLine(marked), 'spring', { ...marker, kind: 'waypoint' });
        expect(orderedRoutePoints(visit).map(p => [p.id, p.drawn])).toEqual([['start', undefined], ['spring', [sketch[0]]], ['finish', [sketch[1]]]]);
        expect(view(visit).total).toBeCloseTo(view(kept).total, 1);
        const back = replacePoint(visit, undefined, 'spring', { ...marker, drawn: undefined });
        expect([back.routeOrder, orderedRoutePoints(back).map(p => p.id)]).toEqual([[], ['start', 'finish']]);
        expect(back.points.find(p => p.id === 'spring')?.legEnd).toBe('finish');
    });

    it('shows a marker on the pass of its own leg where the route rides a road twice, also after a night joins that leg', () => {
        const [start, finish] = testTrip().points;
        const turn: RoutePoint = { id: 'night-1', kind: 'night', night: 1, label: 'Turn', coordinate: [7.6, 47.16] };
        const trip: Trip = { ...testTrip(), days: 2, routeOrder: ['night-1'], points: [start, turn, { ...finish, coordinate: [7.601, 47.56] }] };
        // On the outward pass, 8 m from the way back.
        const spring: RoutePoint = { id: 'spring', kind: 'marker', label: 'Spring', coordinate: [7.6, 47.2] };
        const dayOf = (plan: Trip) => view(plan).days.findIndex(day => dayStops(plan, testLine(plan), day).some(stop => stop.point.id === 'spring')) + 1;
        expect(dayOf({ ...trip, points: [...trip.points, spring] })).toBe(1);
        const placed = addPointNear(trip, testLine(trip), { ...spring, coordinate: [7.6009, 47.2] });
        expect(placed.points.at(-1)?.legEnd).toBe('finish');
        const anchored = { ...trip, points: [...trip.points, { ...spring, legEnd: 'finish' }] };
        expect(dayOf(anchored)).toBe(2);
        const split = pin(anchored, 2, [7.6009, 47.3], 'Hut');
        expect(orderedRoutePoints(split).map(p => p.id)).toEqual(['start', 'night-1', 'night-2', 'finish']);
        expect(dayOf(split)).toBe(2);
    });

    it('gives a point added on a drawn line with elevations the elevation of the line there', () => {
        const drawn = setDrawnLeg(testTrip(), 'finish', [[7.4, 47.6, 300], [7.0, 47.6, 500]]);
        const split = insertPoint(drawn, 'finish', [7.3, 47.6]);
        const [, added, finish] = orderedRoutePoints(split);
        expect(added.drawn).toEqual([[7.4, 47.6, 300], [7.3, 47.6, expect.closeTo(350, 0)]]);
        expect(finish.drawn).toEqual([[7.3, 47.6, expect.closeTo(350, 0)], [7.0, 47.6, 500]]);
    });
});

describe('route endpoints', () => {
    it.each(['route', 'trip'] as const)('builds a %s from either endpoint and promotes points in route order', mode => {
        const empty = emptyTrip(mode);
        expect(planView(empty, undefined).coordinates).toEqual([]);
        expect(planView(empty, undefined).days).toEqual([]);
        const finish = setEndpoint(empty, 'finish', [8, 48], 'Destination');
        expect(planView(finish, undefined).coordinates).toEqual([]);
        expect(planView(finish, undefined).days).toEqual([]);
        const complete = setEndpoint(finish, 'start', [7.8, 48], 'Origin');
        const startId = complete.points.find(p => p.kind === 'start')!.id;
        const finishId = finish.points[0].id;
        const a: RoutePoint = { id: 'a', kind: 'waypoint', label: 'A', coordinate: [7.9, 48] };
        const b: RoutePoint = { ...a, id: 'b', label: 'B' };
        const trip = { ...complete, points: [...complete.points, a, b, { ...a, id: 'marker', kind: 'marker' as const }], routeOrder: ['a', 'b'] };
        const shorter = removeRoutePoint(trip, startId);
        expect(orderedRoutePoints(shorter).map(p => [p.id, p.kind])).toEqual([['a', 'start'], ['b', 'waypoint'], [finishId, 'finish']]);
        const both = removeRoutePoint(shorter, finishId);
        expect(orderedRoutePoints(both).map(p => [p.id, p.kind])).toEqual([['a', 'start'], ['b', 'finish']]);
        const one = removeRoutePoint(both, 'a');
        expect(one.points.find(p => p.id === 'b')?.kind).toBe('finish');
        expect(planView(one, undefined).coordinates).toEqual([]);
        expect(planView(one, undefined).days).toEqual([]);
        const cleared = removeRoutePoint(one, 'b');
        expect(orderedRoutePoints(cleared)).toEqual([]);
        expect(cleared.points.map(p => p.id)).toEqual(['marker']);
        expect(planView(cleared, undefined).stops).toEqual([]);
    });

    it('promotes a shaping point to a named endpoint when the start or finish goes', () => {
        const point = (id: string, kind: RoutePoint['kind'], lon: number): RoutePoint => ({ id, kind, label: kind === 'via' ? 'Shaping point' : id, coordinate: [lon, 48] });
        const trip: Trip = { ...emptyTrip(), routeOrder: ['v1', 'v2'], points: [point('start', 'start', 8), point('v1', 'via', 8.2), point('v2', 'via', 8.4), point('finish', 'finish', 9)] };
        const noStart = removeRoutePoint(trip, 'start', ([lon]) => lon === 8.2 ? 'Hinterzarten' : undefined);
        expect(orderedRoutePoints(noStart)[0]).toMatchObject({ id: 'v1', kind: 'start', label: 'Hinterzarten' });
        const noFinish = removeRoutePoint(trip, 'finish');
        expect(orderedRoutePoints(noFinish).at(-1)).toMatchObject({ id: 'v2', kind: 'finish', label: 'Finish' });
    });

    it('clears overnight semantics when promoting endpoints, and replaces an endpoint in place', () => {
        const trip = pinNight(testTrip(), undefined, 1, along(.2), 'Camp');
        const next = removeRoutePoint(trip, 'start');
        const start = next.points.find(p => p.kind === 'start')!;
        expect(start.label).toBe('Camp');
        expect(start.night).toBeUndefined();
        expect(start.id).not.toBe('night-1');
        expect(setEndpoint(next, 'start', [7.4, 47.6], 'New start').points.filter(p => p.kind === 'start')).toEqual([
            expect.objectContaining({ id: start.id, label: 'New start', coordinate: [7.4, 47.6] }),
        ]);
    });

    it('extends the finish through the previous destination and preserves the day plan and manual leg', () => {
        const original = setLegMode({ ...pinNight(testTrip(), undefined, 1, along(.2), 'Camp'), mode: 'trip', splits: { 2: .8 } }, 'finish', 'straight');
        const next = setEndpoint(original, 'finish', [5.9, 47.2], 'New destination');
        const order = orderedRoutePoints(next);
        expect(order.slice(-2)).toEqual([
            expect.objectContaining({ id: 'finish', kind: 'waypoint', label: 'Thun', leg: 'straight' }),
            expect.objectContaining({ kind: 'finish', label: 'New destination' }),
        ]);
        expect(next).toMatchObject({ mode: 'trip', days: original.days, splits: { 2: .8 } });
        expect(next.points.find(p => p.kind === 'night')).toEqual(original.points.find(p => p.kind === 'night'));
    });

    it('lets the planner name an endpoint only when the rider gave it no name', () => {
        const start = setEndpoint(emptyTrip(), 'start', [7.8, 48]);
        expect(start.points).toEqual([expect.objectContaining({ kind: 'start', label: 'Start', autoLabel: true })]);
        const finish = setEndpoint(start, 'finish', [8, 48]);
        expect(finish.points[1]).toMatchObject({ kind: 'finish', label: 'Finish', autoLabel: true });
        const named = setEndpoint(finish, 'start', [7.9, 48], 'Origin');
        expect(named.points[0]).toMatchObject({ label: 'Origin' });
        expect(named.points[0].autoLabel).toBeUndefined();
    });

    it('keeps a promoted visit a visit when the loop start moves away from it', () => {
        const point = (id: string, kind: RoutePoint['kind'], lon: number, label = id): RoutePoint => ({ id, kind, label, coordinate: [lon, 48] });
        const trip: Trip = { ...emptyTrip(), routeOrder: ['v'], points: [point('a', 'start', 8),
            { ...point('v', 'waypoint', 8.1, 'Krone'), autoLabel: true, placeId: 'n7' }, point('f', 'finish', 8.2)] };
        const promoted = removeRoutePoint(trip, 'a');
        expect(promoted.points.find(p => p.id === 'v')).toMatchObject({ kind: 'start', label: 'Krone', autoLabel: true });
        expect(startLoopHere(closeLoop(promoted), 'f', [8.15, 48]).points.find(p => p.id === 'v')?.kind).toBe('waypoint');
    });

    it('gives a pinned overnight its explicit name when it comes from an automatically named visit', () => {
        const visit: RoutePoint = { id: 'visit', kind: 'waypoint', autoLabel: true, label: 'Waypoint 1', coordinate: [7.84, 48] };
        const trip = addPointNear(testTrip(), undefined, visit);
        const pinned = pinNight(trip, undefined, 1, visit.coordinate, visit.label, visit.id);
        expect(pinned.points.find(p => p.night === 1)?.autoLabel).toBeUndefined();
        const replaced = pinNight(pinned, undefined, 1, [8.088, 48.279], 'Fuxxbau');
        expect(replaced.points.find(p => p.night === 1)).toMatchObject({ label: 'Fuxxbau', coordinate: [8.088, 48.279] });
        expect(replaced.points.find(p => p.night === 1)?.autoLabel).toBeUndefined();
    });
});

describe('loops', () => {
    // Start, two visits, a shaping point and a finish, joined by straight legs.
    function plan(): Trip {
        const points = ['start', 'a', 'b', 'shape', 'finish'].map((id, i): RoutePoint => ({ id, label: id === 'start' ? 'Home' : id,
            coordinate: [7.8 + i * .01, 48 + (i % 2) * .01], leg: i ? 'straight' : undefined,
            kind: id === 'start' ? 'start' : id === 'finish' ? 'finish' : id === 'shape' ? 'via' : 'waypoint' }));
        return { ...emptyTrip(), points, routeOrder: ['a', 'b', 'shape'] };
    }
    const ids = (trip: Trip) => orderedRoutePoints(trip).map(p => p.id);
    const total = (trip: Trip) => view(trip).total;
    const at = (trip: Trip, id: string) => trip.points.find(p => p.id === id)!.coordinate;

    it('closes into a loop whose figures include the leg back to the start', () => {
        const open = plan();
        const loop = setLegMode(closeLoop(open), 'start', 'straight');
        expect(ids(loop)).toEqual(['start', 'a', 'b', 'shape', 'finish', 'start']);
        expect(loop.points.filter(p => p.kind === 'start' || p.kind === 'finish').map(p => p.id)).toEqual(['start']);
        expect(total(loop)).toBeCloseTo(total(open) + kilometres(at(open, 'finish'), at(open, 'start')));
        expect(isTrip(loop)).toBe(true);
    });

    it('stays a loop through adding, inserting and reordering points', () => {
        const loop = closeLoop(plan());
        const visit: RoutePoint = { id: 'c', kind: 'waypoint', label: 'c', coordinate: [7.9, 48.02] };
        const added = addClickedPoint(loop, undefined, visit);
        expect(ids(added)).toEqual(['start', 'a', 'b', 'shape', 'finish', 'c', 'start']);
        const shaped = insertPoint(loop, 'start', [7.85, 48.03]);
        const back = ids(shaped).at(-2)!;
        expect(ids(shaped)).toEqual(['start', 'a', 'b', 'shape', 'finish', back, 'start']);
        // The shape of the leg back to the start stays on that leg.
        const reordered = reorderPoint(shaped, 'a', 1);
        expect(ids(reordered)).toEqual(['start', 'b', 'a', 'finish', back, 'start']);
        expect(ids(reorderPoint(shaped, 'finish', -2))).toEqual(['start', 'finish', 'a', 'b', 'start']);
        // The start moved to the last place turns the loop: every leg, the closing one too, keeps its shape.
        const turned = reorderPoint(shaped, 'start', 3);
        expect(ids(turned)).toEqual(['a', 'b', 'shape', 'finish', back, 'start', 'a']);
        expect(turned.points.filter(p => p.kind === 'start').map(p => p.id)).toEqual(['a']);
        const removed = removeRoutePoint(reordered, 'a');
        expect(ids(removed)).toEqual(['start', 'b', 'finish', back, 'start']);
        expect([reordered, removed].map(isTrip)).toEqual([true, true]);
    });

    it('moves the start and keeps the order around the loop and every leg', () => {
        const loop = setLegMode(closeLoop(plan()), 'start', 'straight');
        const moved = startLoopHere(loop, 'b', [7.815, 48.005]);
        const start = moved.points.find(p => p.kind === 'start')!;
        expect(ids(moved)).toEqual([start.id, 'b', 'shape', 'finish', 'start', 'a', start.id]);
        // A named start becomes a visit, and its leg is still the one that ends there.
        expect(moved.points.find(p => p.id === 'start')).toMatchObject({ kind: 'waypoint', label: 'Home', leg: 'straight' });
        expect(start.leg).toBe('straight');
        expect(total(moved)).toBeCloseTo(total(loop) + kilometres(at(loop, 'a'), start.coordinate)
            + kilometres(start.coordinate, at(loop, 'b')) - kilometres(at(loop, 'a'), at(loop, 'b')));
        // An unnamed start stays on the line as a shaping point.
        const again = startLoopHere(moved, 'finish', [7.83, 48.02]);
        const next = again.points.find(p => p.kind === 'start')!.id;
        expect(ids(again)).toEqual([next, 'finish', 'start', 'a', start.id, 'b', 'shape', next]);
        expect(again.points.find(p => p.id === start.id)?.kind).toBe('via');
        // So does a start that the planner named after its town.
        const town = { ...loop, points: loop.points.map(p => p.id === 'start' ? { ...p, label: 'Sempach', autoLabel: true } : p) };
        expect(startLoopHere(town, 'b', [7.815, 48.005]).points.find(p => p.id === 'start')?.kind).toBe('via');
        expect(startLoopHere(plan(), 'a', [7.81, 48])).toEqual(plan());
        // Day ends follow the route order, so a pinned night keeps the start.
        const nights = pinNight({ ...loop, mode: 'trip' }, undefined, 1, at(loop, 'b'), 'Camp', 'b');
        expect(startLoopHere(nights, 'shape', [7.835, 48.01])).toBe(nights);
    });

    it('opens with a new finish, and when its last point goes', () => {
        const open = setEndpoint(setLegMode(closeLoop(plan()), 'start', 'straight'), 'finish', [8, 48], 'Away');
        expect(open.loop).toBeUndefined();
        expect(orderedRoutePoints(open).map(p => p.kind)).toEqual(['start', 'waypoint', 'waypoint', 'via', 'waypoint', 'finish']);
        expect(open.points.find(p => p.id === 'start')?.leg).toBeUndefined();
        const made = loopTrip(emptyTrip(), [[7.8, 48], [7.9, 48]]);
        expect(orderedRoutePoints(made).map(p => p.kind)).toEqual(['start', 'via', 'start']);
        const shaped = setLegMode(made, made.points[0].id, 'straight');
        expect(removeRoutePoint(shaped, made.points[1].id)).toMatchObject({ loop: undefined, points: [{ kind: 'start', leg: undefined }] });
        expect(loopTrip(emptyTrip(), [[7.8, 48]])).toEqual(emptyTrip());
    });

    it('turns at the finish and returns through the points of the way out', () => {
        const drawing: Coordinate[] = [[7.812, 48.02], [7.816, 48.03]];
        const open = setDrawnLeg({ ...plan(), splits: { 1: .4 } }, 'b', drawing);
        const marked = { ...open, points: [...open.points, { id: 'm', kind: 'marker' as const, label: 'm', coordinate: at(open, 'a') }] };
        const back = thereAndBack(marked), route = orderedRoutePoints(back);
        expect(route.map(p => p.kind)).toEqual(['start', 'waypoint', 'waypoint', 'via', 'waypoint', 'via', 'via', 'via', 'start']);
        expect(route.slice(5, 8).map(p => p.coordinate)).toEqual(['shape', 'b', 'a'].map(id => at(open, id)));
        expect(new Set(route.map(p => p.id)).size).toBe(8);
        expect(back.points).toHaveLength(marked.points.length + 3);
        expect(back.points.filter(p => p.turnaround).map(p => [p.id, p.kind])).toEqual([['start', 'start'], ['finish', 'waypoint']]);
        expect([back.loop, back.splits, isTrip(back)]).toEqual([true, undefined, true]);
        expect(planTitle(back)).toBe(planTitle(closeLoop(open)).replace('Loop', 'There and back'));
        // Each leg of the way back is its leg of the way out, reversed.
        expect(route.slice(5).map(p => [p.leg, p.drawn])).toEqual([['straight', undefined], ['straight', undefined], ['drawn', drawing.slice().reverse()], ['straight', undefined]]);
        expect(total(back)).toBeCloseTo(2 * total(open));
        expect([open, closeLoop(open), back].map(isThereAndBack)).toEqual([false, false, true]);
        expect(thereAndBack(back)).toBe(back);
        expect(thereAndBack(emptyTrip())).toEqual(emptyTrip());
    });

    it('turns a loop at its last point, which stays a night', () => {
        const loop = pinNight({ ...closeLoop(plan()), mode: 'trip' }, undefined, 2, at(plan(), 'finish'), 'Camp', 'finish');
        const back = thereAndBack(loop);
        expect(ids(back).slice(0, 5)).toEqual(['start', 'a', 'b', 'shape', 'night-2']);
        expect(orderedRoutePoints(back).slice(4).map(p => [p.kind, p.turnaround])).toEqual([['night', true], ['via', undefined], ['via', undefined], ['via', undefined], ['start', true]]);
        // As a finish, the night is a point with no night number.
        const open = oneWay(back), finish = open.points.find(p => p.kind === 'finish')!;
        expect([finish.label, finish.night, finish.id === 'night-2', open.days, isTrip(open)]).toEqual(['Camp', undefined, false, 3, true]);
    });

    it('ends one way at the far point, without the way back and its nights', () => {
        // The way out turns at its shaping point, so the far point is the middle turn.
        const open: Trip = { ...plan(), mode: 'trip', points: plan().points.map(p => p.id === 'shape' ? { ...p, turnaround: true as const } : p) };
        const back = thereAndBack(open), copy = ids(back)[6];
        expect(oneWay(back)).toEqual(open);
        expect(oneWay(pinNight(back, undefined, 2, at(open, 'b'), 'Camp', copy))).toEqual(open);
        expect(oneWay(open)).toBe(open);
    });
});


describe('Trip structural edits', () => {
    const refresh = (trip: Trip) => calculateLine(trip, new AbortController().signal, new LegCache());
    const view = ({ trip, line }: { trip: Trip; line?: RoutingLine }) => planView(trip, line);
    const point = (id: string, kind: RoutePoint['kind'], coordinate: Coordinate, extra: Partial<RoutePoint> = {}): RoutePoint => ({ id, kind, label: id, coordinate, ...extra });
    afterEach(() => vi.unstubAllGlobals());
    it('reverses the point order, routes routed legs again and keeps drawn legs and nights', async () => {
        const fetch = vi.fn(routeService());
        vi.stubGlobal('fetch', fetch);
        const plan: Trip = { ...emptyTrip('trip'), splits: { 2: .7 }, nightStay: { 1: ['hut'] }, routeOrder: ['night-1'], points: [
            point('a', 'start', [8, 48]), point('night-1', 'night', [8.1, 48], { night: 1 }),
            point('c', 'finish', [8.2, 48], { leg: 'drawn', drawn: [[8.15, 48.01, 300], [8.12, 48.01, 310]] }),
        ] };
        const line = await refresh(plan);
        const trip = reverseTrip(plan), next = { trip, line: await refresh(trip) };
        expect(next.trip.points.map(p => [p.id, p.kind, p.leg ?? 'routed', p.night])).toEqual([['c', 'start', 'routed', undefined], ['night-2', 'night', 'drawn', 2], ['a', 'finish', 'routed', undefined]]);
        expect(next.trip.points[1].drawn).toEqual([[8.12, 48.01, 310], [8.15, 48.01, 300]]);
        expect(JSON.parse(fetch.mock.calls.at(-1)![1].body as string).points).toEqual([[8.1, 48], [8, 48]]);
        expect(view(next).coordinates).toEqual([...line.coordinates].reverse());
        expect(next.trip.splits?.[1]).toBeCloseTo(.3);
        expect(next.trip.nightStay).toEqual({ 2: ['hut'] });
    });
    it('reverses a loop and keeps its start, which holds the closing leg', async () => {
        const plan: Trip = { ...emptyTrip(), loop: true, routeOrder: ['a', 'b'], points: [point('home', 'start', [8, 48], { leg: 'straight' }),
            point('a', 'waypoint', [8.1, 48], { leg: 'drawn', drawn: [[8.05, 47.99]] }), point('b', 'waypoint', [8.1, 48.1], { leg: 'straight' })] };
        const line = await refresh(plan);
        const trip = reverseTrip(plan), next = { trip, line: await refresh(trip) };
        expect(next.trip.loop).toBe(true);
        expect(next.trip.points.map(p => [p.id, p.kind, p.leg])).toEqual([['home', 'start', 'drawn'], ['b', 'waypoint', 'straight'], ['a', 'waypoint', 'straight']]);
        expect(view(next).coordinates).toEqual([...line.coordinates].reverse());
        const marked = { ...plan, points: [...plan.points, point('m', 'marker', [8.1, 48.05], { legEnd: 'home' })] };
        const reversed = { trip: reverseTrip(marked) };
        expect(reversed.trip.points.find(p => p.id === 'm')?.legEnd).toBe('b');
    });
    it('keeps each marker in its own day when an out-and-back is reversed', async () => {
        const out: Coordinate[] = [[7.6, 47.5], [7.62, 47.5]], spot: Coordinate = [7.61, 47.5];
        const trip = importedTrip({}, [{ name: 'out', line: out, waypoints: [{ label: 'Out', coordinate: spot }] },
            { name: 'back', line: out.slice().reverse(), waypoints: [{ label: 'Back', coordinate: spot }] }]);
        const days = ({ trip, line }: { trip: Trip; line?: RoutingLine }) => view({ trip, line }).days.map(day => dayStops(trip, line, day).map(stop => stop.point.label));
        const line = await refresh(trip);
        expect(days({ trip, line })).toEqual([['Out'], ['Back']]);
        const reversed = reverseTrip(trip);
        expect(days({ trip: reversed, line: await refresh(reversed) })).toEqual([['Back'], ['Out']]);
    });
    it('repartitions only the requested day range and preserves the original plan', () => {
        const trip = { ...testTrip(), splits: { 1: .3, 2: .7 } }, before = structuredClone(trip);
        const line = testLine(trip), total = planView(trip, line).total;
        const next = repartitionDays(trip, line, [.3 * total, .7 * total], [.5 * total]);
        expect(next.days).toBe(4);
        expect(next.splits).toEqual({ 1: .3, 2: .5, 3: .7 });
        expect(repartitionDays(next, line, [0, total], []).days).toBe(1);
        expect(trip).toEqual(before);
        expect(() => repartitionDays(trip, line, [0, total], Array.from({ length: maxRidingDays }, (_, i) => total * (i + 1) / (maxRidingDays + 1))))
            .toThrow('A trip can have up to');
    });
    it('keeps pinned nights out of repartition', () => {
        const trip = testTrip(), line = testLine(trip), total = planView(trip, line).total;
        expect(() => repartitionDays(pinNight(trip, line, 1, along(.3), 'Camp'), line, [0, total], [])).toThrow('Unpin');
    });
});

describe('official day boundaries', () => {
    it('reverses stage labels and keeps the trail through a moved or released night', () => {
        const pinned = pin(pin(testTrip(), 1, along(.3), 'Night one'), 2, along(.7), 'Night two');
        const trip: Trip = { ...pinned, days: 3, points: pinned.points.map(p => ({ ...p,
            stages: p.kind === 'start' ? [null, 5] : p.kind === 'finish' ? [7, null] : p.night === 1 ? [5, 6] : [6, 7] })) };
        const labels = (t: Trip) => view(t).days.map(day => dayStage(t, day));
        expect(labels(reverseTrip(trip))).toEqual([7, 6, 5]);
        expect(labels(pin(trip, 1, along(.3), 'Renamed'))).toEqual([5, 6, 7]);
        const unrouted = pinNight(trip, undefined, 2, along(.72), 'Moved without a line');
        expect(orderedRoutePoints(unrouted).map(p => p.night ?? p.kind)).toEqual(['start', 1, 2, 'via', 'finish']);
        const night = trip.points.find(p => p.night === 1)!;
        const marked = replacePoint(trip, testLine(trip), night.id, { ...night, kind: 'marker', id: 'camp-marker', night: undefined });
        expect(marked.points.find(p => p.kind === 'marker')?.legEnd).toBe(marked.routeOrder[0]);
        for (const edited of [pin(trip, 1, along(.4), 'Moved'), releaseNight(trip, 1), marked]) {
            expect(isTrip(edited)).toBe(true);
            expect(labels(edited)).toEqual([undefined, undefined, 7]);
            const via = orderedRoutePoints(edited).find(p => p.kind === 'via');
            expect(via?.coordinate).toEqual(along(.3));
            expect(via?.stages).toBeUndefined();
        }
    });
});

describe('joining and splitting days', () => {
    // Four days: a kept night at the end of a trail stage, a moved day end, and a kept night with a marker on its leg and
    // a kind of place to sleep of its own.
    const fourDays = (): Trip => {
        const first = pin({ ...testTrip(), days: 4 }, 1, along(.3), 'Olten');
        const kept = pin(setSplit(first, testLine(first), 2, .5), 3, along(.8), 'Bern');
        return { ...kept, nightStay: { 3: ['camp'] },
            points: [...kept.points.map(p => p.night === 1 ? { ...p, stages: [1, 2] as [number, number] } : p),
                { id: 'view', kind: 'marker', label: 'View', coordinate: along(.7), legEnd: 'night-3' }] };
    };
    const ends = (trip: Trip) => view(trip).days.map(day => day.to);

    it('joins at a kept night, which stays on the route as a shaping point, and renumbers the nights after it', () => {
        const trip = fourDays(), joined = joinDays(trip, 1);
        expect(orderedRoutePoints(joined).map(p => p.coordinate)).toEqual(orderedRoutePoints(trip).map(p => p.coordinate));
        expect(orderedRoutePoints(joined).map(p => p.night ?? p.kind)).toEqual(['start', 'via', 2, 'finish']);
        expect(orderedRoutePoints(joined)[1]).toMatchObject({ kind: 'via', label: 'Shaping point' });
        expect(orderedRoutePoints(joined)[1].stages).toBeUndefined();
        expect(joined).toMatchObject({ days: 3, daysSet: true, splits: { 1: .5 }, nightStay: { 2: ['camp'] } });
        expect(joined.points.find(p => p.id === 'view')?.legEnd).toBe('night-2');
        expect(ends(joined)).toEqual([.5, ends(trip)[2], 1]);
        expect(isTrip(joined)).toBe(true);
    });

    it('joins at a moved day end, which goes', () => {
        const joined = joinDays(fourDays(), 2);
        expect(joined).toMatchObject({ days: 3, splits: undefined, nightStay: { 2: ['camp'] } });
        expect(ends(joined)).toEqual([ends(fourDays())[0], ends(fourDays())[2], 1]);
    });

    it('splits the shown day in the middle of its riding time and renumbers the nights after it', () => {
        const trip = fourDays(), day = view(trip).days[2], split = splitDay(trip, testLine(trip), day);
        expect(split.points.filter(p => p.kind === 'night').map(p => p.id).sort()).toEqual(['night-1', 'night-4']);
        expect(split).toMatchObject({ days: 5, daysSet: true, splits: { 2: .5, 3: expect.closeTo(.65, 6) }, nightStay: { 4: ['camp'] } });
        expect(split.points.find(p => p.id === 'view')?.legEnd).toBe('night-4');
        expect(ends(split)).toEqual([ends(trip)[0], .5, expect.closeTo(.65, 6), ends(trip)[2], 1]);
        // The first half of this line takes twice as long per kilometre, so the riding time from .25 to the finish halves at .5,
        // not at .625.
        const two = { ...testTrip(), days: 2 }, line = testLine(two), km = view(two).total;
        const slow: RoutingLine = { ...line, coordinates: [line.coordinates[0], along(.5), line.coordinates[1]], elevation: [null, null, null],
            elapsed: [0, km * 240, km * 360], seconds: km * 360 };
        expect(splitDay(two, slow, { number: 2, from: .25, to: 1 }).splits?.[2]).toBeCloseTo(.5, 6);
        expect(splitDay(two, undefined, { number: 2, from: .5, to: 1 })).toBe(two);
        const longest = setDays(testTrip(), maxRidingDays);
        expect(splitDay(longest, testLine(longest), view(longest).days[0])).toBe(longest);
    });
});
