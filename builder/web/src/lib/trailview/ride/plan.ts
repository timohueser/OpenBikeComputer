/** What a ride on the trainer knows of its route. */
import type { Bike, RideRecord } from '../../library/records';
import { hasEndpoints, planTitle, planView } from '../../planner/editor';
import { coordinateAt, cumulative, type Coordinate } from '../../planner/geo';
import { isPlan, planSummary } from '../../planner/library';
import { profileAscent, profileSamples, type ProfileSample } from '../../planner/profile-data';
import { LegCache } from '../../planner/route-legs';
import { calculateLine, type Surface } from '../../planner/routing';
import { nightBadge, routeColours, routeNights } from '../../planner/trailview-route';
import type { RoutePin } from '../route/route';
import { indoor, ridesOn, routeKey, stopped } from './indoor';

export interface RidePlan {
    name: string;
    bike: Bike;
    line: Coordinate[];
    profile: readonly ProfileSample[];
    surfaces?: readonly (Surface | null)[];
    /** The climb from this share of the line to its end, in metres. */
    climb: (from: number) => number;
    /** The pins that stand along the route, such as its nights. */
    pins?: readonly RoutePin[];
    /** The earlier rides on this route, the last one first. */
    earlier: readonly RideRecord[];
}

/** The place where a ride begins: where the last one stopped on the way, else the start of the route. */
export function firstPlace({ line, earlier }: Pick<RidePlan, 'line' | 'earlier'>): { metres: number; at: Coordinate } {
    const length = cumulative(line).at(-1)! * 1000, metres = stopped(earlier[0], length) ?? 0;
    return { metres, at: coordinateAt(line, metres / length) };
}

/** Reads the copy of the route with this id, and asks the router for its line. An error says to the rider why there is nothing to ride. */
export async function readPlan(id: string, stop: AbortSignal): Promise<RidePlan & { colours: readonly string[] }> {
    const route = await indoor.route(id);
    if (!route || !isPlan(route)) throw new Error('This route is not in the library.');
    const { trip } = route;
    if (!hasEndpoints(trip)) throw new Error('This route has no start and finish.');
    const routed = await calculateLine(trip, stop, new LegCache()), { line, days } = planView(trip, routed), coordinates = line!.coordinates;
    const length = cumulative(coordinates).at(-1)! * 1000;
    if (length < 1) throw new Error('This route is too short to ride.');
    // The planner can hand over a route before it has its line. The Routes page shows no route without a summary.
    if (!route.summary) void indoor.setSummary(id, planSummary(trip, routed), trip).catch(() => {});
    return {
        name: route.name || planTitle(trip), bike: trip.bike ?? 'touring', line: coordinates, profile: profileSamples(line), surfaces: line!.edges.surfaces, climb: from => profileAscent(from, 1, line),
        pins: routeNights(trip).map(night => ({ coordinate: night.coordinate, colour: night.color, badge: nightBadge(night) })),
        colours: routeColours(line, days).day, earlier: await ridesOn(routeKey(coordinates, length)),
    };
}
