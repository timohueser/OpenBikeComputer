import { fetchPlaceDetails } from './details';
import type { Place } from '../editor';
import type { Coordinate } from '../geo';
import type { RoutingLine } from '../routing';
import { config } from '../map-data';
import { releaseFetch } from '../release';
import { searchLine, searchStretch } from './plan';
import { routeSegments } from './segments';

// Values of the query language are strings: the search contract (`planner/search/query/contract.json`) lists them.
export type Quantity = { value: number; unit: string };
export type QueryDay = number | 'today' | 'tomorrow' | 'every';
export type Along = { ref: string; at?: Quantity; from?: Quantity; to?: Quantity };
export type QueryPoint = { name: string; source?: string } | { kind: string } | { here: true } | { plan: 'start' | 'end' } | { day: QueryDay; part?: string } | { along: Along };
export type Where = { anchor?: Coordinate; scope?: string; day?: QueryDay; part?: string; section?: true; near?: QueryPoint[]; along?: Along; before?: QueryPoint; after?: QueryPoint };
export interface QueryRequest {
    type: string;
    what?: string[] | string; cuisine?: string; name?: string; where?: Where; near?: QueryPoint;
    from?: QueryPoint; to?: QueryPoint; via?: QueryPoint[]; point?: QueryPoint; at?: QueryPoint;
    day?: QueryDay; days?: number; kind?: string; bike?: string; goal?: string;
    open?: { weekday?: string; day?: QueryDay; now?: true };
    radius?: Quantity; every?: Quantity; per_day?: Quantity; min?: Quantity;
    ignored?: string[];
}
export interface SearchContext {
    view: [number, number, number, number]; here?: Coordinate; startDate?: string;
    /** The full route: `km` and `seconds` hold one value per coordinate. `line` is the routed line of these coordinates. */
    plan: { hiking?: boolean; coordinates: Coordinate[]; km: readonly number[]; seconds?: number[]; line?: RoutingLine; days: { number: number; from: number; to: number }[];
        points: { id: string; label: string; coordinate: Coordinate; kind: string; placeKind?: string }[] };
}
/** The status at search time; `closesAt` is the local clock time of a closure within the next hour. */
export interface HoursStatus { state: 'open' | 'closed' | 'unknown'; closesAt?: string }
export interface Destination {
    source: string; name: string; kind: string; lon: number; lat: number; city: string; region: string; country?: string;
    postcode?: string; precision: 'place' | 'street' | 'house';
    /** The bounds of the record; a record with no extent has its point. */
    west?: number; south?: number; east?: number; north?: number;
    opening_hours?: string; opening?: string; hoursStatus?: HoursStatus;
    website?: string; phone?: string; description?: string; ele?: number | null;
    content?: import('../place-content').PlaceContent;
}
export interface SearchPlace extends Destination { distance: number; position?: { along: number; distance: number } }
export interface ResolvedPoint { coordinate: Coordinate; label: string; source?: string; kind?: string; detail?: string; along?: number }
export interface QueryChange {
    op: 'route' | 'end_day' | 'add_point' | 'remove_point' | 'split' | 'join' | 'reverse';
    point?: ResolvedPoint; points?: ResolvedPoint[]; day?: number; id?: string; kind?: string;
    range?: [number, number]; count?: number; boundaries?: number[]; bike?: string; goal?: string; days?: number; perDay?: Quantity;
}
export interface SearchAnswer {
    type: 'places' | 'change' | 'stretches' | 'unresolved'; request: QueryRequest;
    endpoint?: { coordinate: Coordinate; radius: number }; range?: [number, number]; widths?: number[];
    results?: SearchPlace[]; changes?: QueryChange[]; description?: string;
    stretches?: { from: number; to: number; label: string; coordinates: Coordinate[] }[];
    hasMore?: boolean; canRetry?: boolean; area?: string; note?: string; notice?: string;
    /** `location`: the request needs the position of the rider, and the context has none. */
    code?: 'location';
}
export type SearchState = { loading: boolean; error: string; answer: SearchAnswer | null };
export function placeDetails(source: string, coordinate: Coordinate, signal: AbortSignal) {
    return fetchPlaceDetails(config.search, source, coordinate, signal);
}
/** The place with the details that search found for it. */
export function withDetails(place: Place, found: SearchPlace | null | undefined): Place {
    return found ? { ...place, website: found.website, phone: found.phone, content: found.content, description: found.description || place.description,
        openingHours: found.opening_hours, hoursStatus: found.hoursStatus, locality: found.city, ele: found.ele ?? undefined } : place;
}
/** The route is simplified and its segments are found here, at most once per route (see `searchLine` and `routeSegments`),
 * and never on a route change alone. A `request` that reads only the kilometres `stretch` of the route sends only these. */
export async function searchPlaces(q: string, context: SearchContext, limit: number, signal: AbortSignal, request?: QueryRequest, stretch?: [number, number]): Promise<SearchAnswer> {
    const { coordinates, km, seconds, line, ...rest } = context.plan;
    const plan = stretch ? searchStretch(context.plan, stretch) : { ...rest, ...searchLine(coordinates, km, seconds), segments: line && routeSegments(line) };
    const response = await releaseFetch(`${config.search}/query`, { method: 'POST', signal, headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ ...context, plan, q, limit, request }) });
    const result = await response.json();
    if (!response.ok) throw new Error(result.error || 'Search failed. Try again.');
    return result;
}
