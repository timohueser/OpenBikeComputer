/** Trip validation and list titles must work before the map catalogue loads. */
import type { RoutePoint, Trip } from './editor';

/** The device reads 32 days of a trip object (`MAX_TRIP_DAYS` of `obc-route`). */
export const partDays = 32;
/** A plan goes to the device as two trip objects of `partDays` days at most. */
export const maxRidingDays = 2 * partDays;

/** A kind of place to sleep. */
export type Stay = 'camp' | 'hut' | 'hostel' | 'hotel';
export const allStay: Stay[] = ['camp', 'hut', 'hostel', 'hotel'];
/** The stay kinds of a plan. A saved plan may name a kind that is gone: it is ignored, and with none left, all kinds count. */
export function knownStay(kinds: readonly string[] = allStay): Stay[] {
    const known = allStay.filter(kind => kinds.includes(kind));
    return known.length ? known : allStay;
}

/** The title of a plan: the name of its signed route, else its start and finish. */
export function planTitle(trip: Trip): string {
    const start = trip.points.find(p => p.kind === 'start'), finish = trip.points.find(p => p.kind === 'finish');
    return trip.name ? trip.name : start && trip.loop ? `${isThereAndBack(trip) ? 'There and back' : 'Loop'} from ${start.label}` : start && finish ? `${start.label} → ${finish.label}`
        : start ? `From ${start.label}` : finish ? `To ${finish.label}` : 'New route';
}

/** The start, the points of `routeOrder`, then the finish; a loop ends at its start again. */
export function orderedRoutePoints(trip: Trip): RoutePoint[] {
    const byId = new Map(trip.points.map(p => [p.id, p]));
    const start = trip.points.filter(p => p.kind === 'start');
    return [...start, ...trip.routeOrder.flatMap(id => byId.get(id) ?? []), ...trip.loop ? start : trip.points.filter(p => p.kind === 'finish')];
}

/** The number of each visit of `route`, the route points in order: the list and the map show it. The two ends, a point
 * where the route turns back and, in a trip of more days, a night have signs of their own and take no number. */
export function visitNumbers(route: RoutePoint[], multi: boolean): Map<string, number> {
    const visits = route.slice(1, -1).filter(p => !p.turnaround && !['via', 'pass', 'marker'].includes(p.kind) && !(multi && p.kind === 'night'));
    return new Map(visits.map((p, i) => [p.id, i + 1]));
}

/** A loop that turns back at a point between its start and its return to the start. */
export function isThereAndBack(trip: Trip): boolean {
    return !!trip.loop && orderedRoutePoints(trip).slice(1, -1).some(p => p.turnaround);
}
