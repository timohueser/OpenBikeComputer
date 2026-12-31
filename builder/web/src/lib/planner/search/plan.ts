import { cumulative, simplify, type Coordinate } from '../geo';
import type { PlanView, Trip } from '../editor';
import { round } from './segments';
import type { SearchContext } from './types';
import contract from '../../../../../../planner/search/query/contract.json' with { type: 'json' };

type SearchLine = { coordinates: Coordinate[]; km: number[]; hours?: number[] };
const lines = new WeakMap<Coordinate[], { seconds?: number[]; line: SearchLine }>();

/** The route line a search request carries. Each kept point keeps its kilometre and riding
 *  hour on the full line, so route positions do not move when points drop out. A route's
 *  line is computed at its first query and reused until the route changes. */
export function searchLine(coordinates: Coordinate[], km: readonly number[], seconds?: number[]): SearchLine {
    const cached = lines.get(coordinates);
    if (cached && cached.seconds === seconds) return cached.line;
    // Douglas–Peucker over two errors: the distance from the kept line, and the riding time against the time
    // interpolated by kilometre between kept points. A line over the search limit doubles both tolerances until it fits.
    let kept: number[];
    for (let scale = 1; ; scale *= 2) {
        kept = simplify(coordinates, OFFSET_KM * scale, seconds && ((i, a, b) =>
            (seconds[i] - seconds[a] - (seconds[b] - seconds[a]) / (km[b] - km[a] || 1) * (km[i] - km[a])) / (DELAY_SECONDS * scale)));
        if (kept.length <= contract.line_points) break;
    }
    const line = {
        coordinates: kept.map(i => coordinates[i].map(v => round(v, 5)) as Coordinate),
        // The last kilometre stays exact: the planner sends the last day's end as the route length.
        // No rounded kilometre may pass it, or the kilometres stop rising.
        km: kept.map(i => i === coordinates.length - 1 ? km[i] : Math.min(round(km[i], 3), km[coordinates.length - 1])),
        hours: seconds && kept.map(i => round(seconds[i] / 3600, 3)),
    };
    lines.set(coordinates, { seconds, line });
    return line;
}

// A larger offset cuts the corners of hairpins, and places beside them move along the route.
const OFFSET_KM = .01;
// Search places hour marks between kept points by kilometre. Ten seconds of riding is about as
// far as the offset moves a place along the route.
const DELAY_SECONDS = 10;

/** The plan of a search of the kilometres `from` to `to` only. Its line is that part of `searchLine`, at the kilometres of
 *  the full route, with a point beyond each end: search reads the line across a cut to tell a place at the cut from one past
 *  it. A part simplified by itself keeps other points on the two ways of an out-and-back, which moves places between them. */
export function searchStretch({ hiking, coordinates, km, seconds }: SearchContext['plan'], [from, to]: [number, number]) {
    const line = searchLine(coordinates, km, seconds);
    const first = Math.max(0, line.km.findIndex(at => at >= from) - 1), after = line.km.findIndex(at => at > to);
    const last = after < 0 ? line.km.length : after + 1;
    return { hiking, coordinates: line.coordinates.slice(first, last), km: line.km.slice(first, last), days: [], points: [] };
}

/** The plan that a search request carries: the line of `view`, its days in km, and the points of `trip`. */
export function searchPlan(trip: Trip, view: PlanView): SearchContext['plan'] {
    const { coordinates, line, total } = view;
    return { hiking: trip.bike === 'hiking', coordinates, km: cumulative(coordinates), seconds: line?.unroutedKm === 0 ? line.elapsed : undefined, line,
        days: view.days.map(d => ({ number: d.number, from: d.from * total, to: d.to * total })),
        points: trip.points.map(p => ({ id: p.id, label: p.label, coordinate: p.coordinate, kind: p.kind, placeKind: p.placeKind })) };
}
