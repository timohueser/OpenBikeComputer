import { distanceIn } from '../settings/format';
import { settings } from '../settings/settings.svelte';
import { cumulative } from './geo';
import type { BikeType } from './riding-profiles';
import { edgeStretches, type Stretch } from './route-closures';
import type { RouteClosure, RoutingLine } from './routing';

/** A shorter stretch gets no note. The rider of a road bike chose the road, so theirs must be longer. */
const noteKm = (bike?: BikeType) => bike === 'road' ? 5 : 2;

// The route bench has the same rules (`planner/router-build/src/bench/measures.rs`): a shorter piece crosses the road or
// joins two ways, and a shorter break, such as a village, does not end a stretch.
const CROSSING_KM = 0.1, BREAK_KM = 0.5;

/** `km` leaves the breaks out. */
export interface MainRoadStretch extends Stretch {
    /** The highest limit on the stretch in km/h. */
    limit: number;
}

const limitOf = (edge: RouteClosure[] | null) => Number(edge?.find(({ kind }) => kind === 'mainroad')?.condition ?? 0);

/** The long stretches where a cyclist follows a main road with a high limit and no mapped place of their own. */
export function mainRoadStretches(line: Pick<RoutingLine, 'coordinates' | 'edges'> | undefined, bike?: BikeType): MainRoadStretch[] {
    const coordinates = line?.coordinates ?? [], limits = line?.edges.closures?.map(limitOf);
    const along = cumulative(coordinates), found: { from: number; to: number; km: number; limit: number }[] = [];
    for (const { from, to, km } of edgeStretches(coordinates, limits, limit => limit > 0)) {
        if (km < CROSSING_KM) continue;
        const limit = Math.max(...limits!.slice(from, to)), last = found.at(-1);
        if (last && along[from] - along[last.to] <= BREAK_KM) Object.assign(last, { to, km: last.km + km, limit: Math.max(last.limit, limit) });
        else found.push({ from, to, km, limit });
    }
    return found.filter(({ km }) => km >= noteKm(bike))
        .map(({ from, to, km, limit }) => ({ coordinates: coordinates.slice(from, to + 1), km, at: along[from], limit }));
}

/** Such as "Main road, limit up to 80 km/h, no cycle lane mapped". */
export const mainRoadLabel = ({ limit }: MainRoadStretch) =>
    `Main road, limit up to ${Math.round(distanceIn(limit * 1000))}\u00a0${settings.units === 'mi' ? 'mph' : 'km/h'}, no cycle lane mapped`;
