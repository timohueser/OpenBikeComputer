/** The days, the climbs and the waypoints of a plan along its calculated line, as the Route page lists them. */
import { dayStops, planView, stopKinds, type Day, type RoutePoint, type Trip } from './editor';
import { cumulative, nearestProgress, type Coordinate } from './geo';
import { profileHeightAt, profileSamples, sampleIndex } from './profile-data';
import type { RoutingLine } from './routing';
import { routeSegments } from './search/segments';

/** A waypoint of the route, numbered from 1 in route order, with its kilometres from the start. */
export interface Waypoint { point: RoutePoint; number: number; km: number }

/** Distances in km from the start. The profile and map use shares of the whole route for both stretches. */
export interface Climb {
    from: number; to: number; ascent: number; gradient: number;
    stretch: [number, number];
    steepest?: { stretch: [number, number]; gradient: number };
}

export function selectedClimb(facts: RouteFacts | undefined, part: [number, number] | null) {
    return part ? facts?.climbs.find(c => c.stretch.every((end, i) => Math.abs(end - part[i]) < 1e-9)) : undefined;
}

/** The length of the stretch that `Climb.steepest` measures. Chosen: a shorter stretch shows the errors of single heights,
 * such as a bridge in the terrain model. */
export const STEEPEST_KM = .5;
// `routeSegments` rounds the ends of a climb to 1 m, so an end is within half a metre of its point.
const EPSILON = 5e-4;

export interface RouteFacts {
    /** The days, each with its waypoints. */
    days: (Day & { stops: Waypoint[]; climbs: Climb[] })[];
    climbs: Climb[];
    stops: Waypoint[];
}

/** A waypoint (with its number) or a night (without) at a share of the line from 0 to 1. */
export interface Pin { share: number; label: string; number?: number; point?: RoutePoint }

export function routeFacts(trip: Trip, line: RoutingLine): RouteFacts {
    const view = planView(trip, line);
    const stops = dayStops(trip, line, { from: 0, to: 1 }).map(({ point, km }, i) => ({ point, km, number: i + 1 }));
    const byId = new Map(stops.map(stop => [stop.point.id, stop]));
    const km = cumulative(line.coordinates), samples = profileSamples(line), total = km.at(-1) || 1;
    const stretch = (a: number, b: number): [number, number] => [Math.max(0, a / total), Math.min(1, b / total)];
    // The heights are linear between the points, so the steepest window starts or ends at a point.
    const steepest = (from: number, to: number) => {
        let best: Climb['steepest'];
        const first = sampleIndex(samples, (from - EPSILON) / total), last = sampleIndex(samples, (to + EPSILON) / total);
        for (const start of km.slice(first, last).flatMap(at => [at, at - STEEPEST_KM])) {
            if (start < from - EPSILON || start + STEEPEST_KM > to + EPSILON) continue;
            const low = profileHeightAt(start / total, samples), high = profileHeightAt((start + STEEPEST_KM) / total, samples);
            if (low === null || high === null) continue;
            const gradient = (high - low) / STEEPEST_KM / 10;
            if (!best || gradient > best.gradient) best = { gradient, stretch: stretch(start, start + STEEPEST_KM) };
        }
        return best;
    };
    const climbs = routeSegments(line).filter(segment => segment.kind === 'climb').map(({ from, to, ascent, gradient }) =>
        ({ from, to, ascent: ascent!, gradient: gradient!, stretch: stretch(from, to), steepest: steepest(from, to) }));
    // A climb spanning a night belongs to the day it starts, including a start rounded onto the night.
    const days = view.days.map(day => ({
        ...day, stops: dayStops(trip, line, day).map(({ point }) => byId.get(point.id)!),
        climbs: climbs.filter(c => c.from >= day.from * total - EPSILON && c.from < day.to * total - EPSILON),
    }));
    return { days, climbs, stops };
}

/** The waypoints and the nights of a plan: on the calculated line when there is one, else at the points of `coordinates`
 * nearest to them, so that they show with no network. */
export function routePins(trip: Trip, coordinates: Coordinate[], line?: RoutingLine): Pin[] {
    if (line) {
        const view = planView(trip, line), total = view.total || 1;
        return [
            ...dayStops(trip, line, { from: 0, to: 1 }).map(({ point, km }, i) => ({ share: km / total, label: point.label, number: i + 1, point })),
            ...view.days.slice(0, -1).map(day => ({ share: day.to, label: day.pinned?.label ?? '' })),
        ];
    }
    const at = (point: RoutePoint) => nearestProgress(coordinates, point.coordinate);
    const stops = trip.points.filter(point => stopKinds.includes(point.kind)).map(point => ({ share: at(point), label: point.label, point }));
    return [
        ...stops.sort((a, b) => a.share - b.share).map((pin, i) => ({ ...pin, number: i + 1 })),
        ...trip.points.filter(point => point.kind === 'night').map(point => ({ share: at(point), label: point.label })),
    ];
}
