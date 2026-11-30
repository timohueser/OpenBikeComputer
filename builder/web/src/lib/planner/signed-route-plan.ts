import { emptyTrip, loopTrip, routeToTrip, type RoutePoint, type Trip } from './editor';
import type { Coordinate } from './geo';
import type { BikeType } from './riding-profiles';
import { routePlan, type CatalogRecord, type RouteRecord, type TrailPart } from './signed-routes';

/** Index 0 in `turnarounds` marks a loop start where the route turns back. The route request sends only interior indices, so it counts once "Start the loop here" moves the start. */
export interface RoutePlan { points: Coordinate[]; turnarounds: number[] }

/** The stage plans of a long route in one plan, each stage finish joined to the next stage start. */
export function joinedPlan(stages: RoutePlan[]): RoutePlan {
    const joined: RoutePlan = { points: [], turnarounds: [] };
    for (const stage of stages) appendPlan(joined, stage);
    return joined;
}

/**
 * The empty plan that a signed route fills: named after the route, with an activity that rides its kind, which the shaping
 * points of the catalog reproduce. A route harder than T2 or S2 needs the Alpine or Technical preset (`specs/route-catalog.md`).
 * The plan keeps the pace and the start date of the open plan `trip`.
 */
export function routeBase(route: CatalogRecord, trip: Trip): Trip {
    const bike = trip.bike ?? 'touring';
    const activity: BikeType = route.kind === 'hiking' || route.kind === 'foot' ? 'hiking' : route.kind === 'mtb' ? 'mtb'
        : ['road', 'gravel', 'touring'].includes(bike) ? bike : 'touring';
    const hardest = route.hardest ?? 0;
    const preset = activity === 'hiking' && hardest > 1 ? 'Alpine' : activity === 'mtb' && hardest > 2 ? 'Technical' : 'Balanced';
    return { ...emptyTrip(), name: route.name ?? route.ref, bike: activity, preset, pace: trip.pace, startDate: trip.startDate };
}

/** A plan of `base` that follows `plan`, from the route's own start. At a turnaround the route turns back. A loop plan ends at its start. */
export function planTrip(base: Trip, { points, turnarounds }: RoutePlan, loop: boolean): Trip {
    const shape = (point: RoutePoint, index: number): RoutePoint => turnarounds.includes(index) ? { ...point, turnaround: true } : point;
    if (loop) {
        const trip = loopTrip(base, points.slice(0, -1));
        return { ...trip, points: trip.points.map(shape) };
    }
    const last = points.length - 1;
    const route = points.map((coordinate, i): RoutePoint => shape({
        id: crypto.randomUUID(), coordinate: [...coordinate],
        ...i === 0 ? { kind: 'start', label: 'Start' } : i === last ? { kind: 'finish', label: 'Finish' } : { kind: 'via', label: 'Shaping point' },
    }, i));
    return { ...base, loop: undefined, splits: undefined, points: route, routeOrder: route.slice(1, -1).map(point => point.id) };
}

/** The index of the first point of the appended plan. */
function appendPlan(joined: RoutePlan, { points, turnarounds }: RoutePlan, adjacent = true): number {
    const last = adjacent && joined.points.at(-1);
    const skip = last && last[0] === points[0][0] && last[1] === points[0][1] ? 1 : 0;
    const offset = joined.points.length - skip;
    joined.turnarounds.push(...turnarounds.map(index => index + offset));
    joined.points.push(...points.slice(skip));
    return offset;
}

export interface StretchPart {
    part: TrailPart;
    record?: RouteRecord;
}

export interface StageEnd {
    stages: NonNullable<RoutePoint['stages']>;
    index?: number;
    coordinate?: Coordinate;
    /** The next plan point after a known boundary inside a missing stretch. */
    beforeIndex?: number;
}

/** Parts arrive in riding order. The catalog's cut belongs to the forward edge between two parts. */
export function stretchPlan(parts: StretchPart[], reverse = false, loop = false): { plan: RoutePlan; ends: StageEnd[] } {
    const plan: RoutePlan = { points: [], turnarounds: [] };
    const ends: StageEnd[] = [];
    let finish: number | undefined;
    for (const [i, { part, record }] of parts.entries()) {
        const before = parts[i - 1]?.part;
        const nextIndex = plan.points.length;
        let start: number | undefined;
        if (record) {
            const stage = routePlan(record);
            if (!!part.backwards !== reverse) {
                stage.points.reverse();
                stage.turnarounds = stage.turnarounds.map(index => stage.points.length - 1 - index);
            }
            start = appendPlan(plan, stage, !before?.missing);
        }
        if (!before || (!(reverse ? part.cut : before.cut) && before.stage !== part.stage)) {
            const stages: StageEnd['stages'] = [before?.stage ?? (loop ? parts.at(-1)?.part.stage ?? null : null), part.stage ?? null];
            const index = finish ?? start;
            const at = before && (!!before.backwards !== reverse ? before.start_udeg : before.end_udeg);
            ends.push(index !== undefined ? { stages, index } : at
                ? { stages, coordinate: [at[0] / 1e6, at[1] / 1e6], beforeIndex: nextIndex } : { stages });
        }
        finish = record ? plan.points.length - 1 : undefined;
    }
    if (loop) {
        const first = plan.points[0], last = plan.points.at(-1)!;
        if (first[0] !== last[0] || first[1] !== last[1]) plan.points.push(first);
        if (plan.turnarounds.includes(plan.points.length - 1)) plan.turnarounds.push(0);
    }
    ends.push({ index: plan.points.length - 1, stages: [parts.at(-1)?.part.stage ?? null, loop ? parts[0].part.stage ?? null : null] });
    return { plan, ends };
}

export function stageTrip(base: Trip, plan: RoutePlan, ends: StageEnd[], loop: boolean, placeName: (at: Coordinate) => string | undefined): Trip {
    const trip = planTrip(base, plan, loop);
    if (ends.every(end => end.stages.every(stage => stage === null))) return routeToTrip(trip, undefined);
    const points = trip.points.slice();
    // Insert from the finish back so plan indices and the order of nights in a missing stretch stay valid.
    for (let night = ends.length - 1; night >= 0; night--) {
        const { stages, index, coordinate, beforeIndex } = ends[night];
        if (night === 0 || night === ends.length - 1) {
            if (!loop || night === 0) points[index!] = { ...points[index!], stages };
        } else if (index !== undefined || coordinate) {
            const at = coordinate ?? points[index!].coordinate;
            const point: RoutePoint = { ...index !== undefined && points[index], kind: 'night', id: `night-${night}`,
                night, coordinate: at, label: placeName(at) ?? 'Overnight spot', stages };
            if (index !== undefined) points[index] = point;
            else points.splice(beforeIndex!, 0, point);
        }
    }
    return { ...trip, mode: 'trip', days: ends.length - 1, daysSet: true, points,
        routeOrder: points.filter(p => p.kind !== 'start' && p.kind !== 'finish').map(p => p.id) };
}
