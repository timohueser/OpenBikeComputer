import type { RoutePoint, Trip } from './editor';
import { allStay, maxRidingDays, type Stay } from './trip';
import type { Coordinate } from './geo';
import { ridingProfiles } from './riding-profiles';

function record(value: unknown): value is Record<string, unknown> {
    return value !== null && typeof value === 'object' && !Array.isArray(value);
}

function finite(value: unknown): value is number {
    return typeof value === 'number' && Number.isFinite(value);
}

function integer(value: unknown, min: number, max: number): value is number {
    return finite(value) && Number.isInteger(value) && value >= min && value <= max;
}

function coordinate(value: unknown): value is Coordinate {
    return Array.isArray(value) && value.length === 2 && value.every(finite) && Math.abs(value[0]) <= 180 && Math.abs(value[1]) <= 90;
}

/** Kinds it does not know are ignored, so a plan saved with a kind that is gone still opens. */
function stay(value: unknown): boolean {
    return Array.isArray(value) && new Set(value).size === value.length && value.every(kind => typeof kind === 'string')
        && value.some(kind => allStay.includes(kind as Stay));
}

function point(value: unknown): value is RoutePoint {
    return record(value) && typeof value.id === 'string' && value.id.length > 0 && typeof value.label === 'string'
        && coordinate(value.coordinate)
        && typeof value.kind === 'string' && ['start', 'finish', 'pass', 'via', 'waypoint', 'night', 'marker'].includes(value.kind)
        && (value.leg === undefined || (typeof value.leg === 'string' && ['routed', 'straight', 'drawn'].includes(value.leg)))
        && (value.drawn === undefined || (Array.isArray(value.drawn) && value.drawn.every(c =>
            Array.isArray(c) && (coordinate(c) || (c.length === 3 && coordinate(c.slice(0, 2)) && finite(c[2]))))))
        && (value.placeKind === undefined || typeof value.placeKind === 'string')
        && (value.placeId === undefined || typeof value.placeId === 'string')
        && (value.locality === undefined || typeof value.locality === 'string')
        && (value.autoLabel === undefined || typeof value.autoLabel === 'boolean')
        && (value.stages === undefined || (Array.isArray(value.stages) && value.stages.length === 2
            && value.stages.every(stage => stage === null || integer(stage, 1, Number.MAX_SAFE_INTEGER))))
        && (value.turnaround === undefined || value.turnaround === true)
        && (value.note === undefined || typeof value.note === 'string')
        && (value.legEnd === undefined || typeof value.legEnd === 'string');
}

/** Browser records and imported files must satisfy the route model. `budget`, `target`, `limit`, `climbTarget` and `sleep`
 * of older plans pass with any value. */
export function isTrip(value: unknown): value is Trip {
    if (!record(value) || !integer(value.days, 1, maxRidingDays)
        // IndexedDB preserves holes. Unlike every, includes visits them as undefined.
        || !Array.isArray(value.points) || value.points.includes(undefined) || !value.points.every(point)
        || (value.daysSet !== undefined && value.daysSet !== true)
        || (value.stay !== undefined && !stay(value.stay))
        || (value.mode !== undefined && value.mode !== 'route' && value.mode !== 'trip')
        || (value.name !== undefined && typeof value.name !== 'string')
        || (value.startDate !== undefined && (typeof value.startDate !== 'string' || !/^\d{4}-\d{2}-\d{2}$/.test(value.startDate)
            || !Number.isFinite(Date.parse(value.startDate)) || new Date(value.startDate).toISOString().slice(0, 10) !== value.startDate))
        || (value.loop !== undefined && value.loop !== true)) return false;

    const { points, days } = value;
    const ids = new Set(points.map(point => point.id));
    const nights = points.filter(point => point.kind === 'night');
    const route = points.filter(point => point.kind !== 'marker');
    const starts = route.filter(point => point.kind === 'start').length;
    const finishes = route.filter(point => point.kind === 'finish').length;
    if (ids.size !== points.length || starts > 1 || finishes > 1
        || (value.loop ? route.length < 2 || starts !== 1 || finishes !== 0
            : route.length >= 2 ? starts !== 1 || finishes !== 1 : starts + finishes !== route.length)
        || nights.some(point => !integer(point.night, 1, days - 1) || point.id !== `night-${point.night}`)
        || new Set(nights.map(point => point.night)).size !== nights.length) return false;

    // With unique point IDs, this makes the route order a permutation of the points between the start and the finish.
    const order = value.routeOrder, middle = route.filter(point => point.kind !== 'start' && point.kind !== 'finish');
    if (!Array.isArray(order) || order.length !== middle.length || !middle.every(point => order.includes(point.id))) return false;
    if (value.splits !== undefined && (!record(value.splits) || !Object.entries(value.splits).every(([night, progress]) =>
        integer(Number(night), 1, days - 1) && finite(progress) && progress >= 0 && progress <= 1))) return false;
    if (value.nightStay !== undefined && (!record(value.nightStay) || !Object.entries(value.nightStay).every(([night, kinds]) =>
        integer(Number(night), 1, days - 1) && stay(kinds)))) return false;

    if (value.bike !== undefined && (typeof value.bike !== 'string' || !Object.hasOwn(ridingProfiles, value.bike))) return false;
    // A reader routes a preset that the activity does not have with Balanced (`planPreset`), and an unknown pace is Moderate (`planPace`).
    return (value.preset === undefined || typeof value.preset === 'string') && (value.pace === undefined || typeof value.pace === 'string');
}
