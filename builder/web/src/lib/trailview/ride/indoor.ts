/** The rides on the trainer. They are in a database of their own, so no list, total, group or sync of the real rides sees them.
 * It also holds a copy of each route that was ridden: the plan can change, or never be saved, and the ride still goes on. */
import { MediaQuery } from 'svelte/reactivity';
import { addPhoto } from '../../library/photos';
import { Library } from '../../library/store';
import type { RideRecord, RouteRecord, RouteSummary } from '../../library/records';
import { lineCoordinates } from '../../library/summary';
import type { Coordinate } from '../../planner/geo';
import { ROUTES } from '../../routes';

export const indoor = new Library(undefined, 'obc-indoor');

let wide: MediaQuery | undefined;
/** Whether this window can show the ride: it needs WebGPU, and its figures need room. */
export const canRide = () => 'gpu' in navigator && (wide ??= new MediaQuery('min-width: 761px')).current;

/** Opens the screen of the ride with this route. */
export async function rideIndoors(route: RouteRecord): Promise<void> {
    await indoor.keepRoute(route);
    location.hash = `${ROUTES.trainer}/${route.id}`;
}

/** Names a route by its ends and its length: a change of the plan between them that keeps both is the same route. */
export function routeKey(line: readonly Coordinate[], lengthM: number): string {
    const end = ([lon, lat]: Coordinate) => `${lon.toFixed(3)},${lat.toFixed(3)}`;
    return `${end(line[0])} ${end(line[line.length - 1])} ${Math.round(lengthM / 100)}`;
}

/** Whether two keys name one route: the ends may differ in their last digit and the length by half a percent, as after new map data. */
export function sameRoute(a: string, b: string): boolean {
    const [one, two] = [a, b].map(key => key.split(/[ ,]/).map(Number));
    return one.every((value, i) => Math.abs(value - two[i]) <= (i < 4 ? 0.0015 : Math.max(1, value / 200)));
}

/** The rides on a route, the last one first. */
export const ridesOn = async (route: string): Promise<RideRecord[]> =>
    (await indoor.rides()).filter(ride => ride.indoor && sameRoute(ride.indoor.route, route)).sort((a, b) => b.summary.start - a.summary.start);

/** A ride that ended nearer than this to an end of its route has nothing left to ride, in metres. */
const NEAR_M = 150;
/** Where on a route of this length the ride stopped on the way, in metres. */
export function stopped(ride: RideRecord | undefined, lengthM: number): number | undefined {
    const to = ride?.indoor?.to;
    return to !== undefined && to > NEAR_M && to < lengthM - NEAR_M ? to : undefined;
}

/** The last ride that stopped on the way, with its route and the place, in metres. A later ride on the same route counts in its
 * place, and a route that has another line since has no ride to go on with. */
export function unfinished<R extends { summary: RouteSummary | null }>(rides: readonly RideRecord[], routes: readonly R[]): { ride: RideRecord; route: R; at: number } | undefined {
    const passed: string[] = [];
    for (const ride of [...rides].sort((a, b) => b.summary.start - a.summary.start)) {
        const key = ride.indoor?.route;
        if (!key || passed.some(other => sameRoute(other, key))) continue;
        passed.push(key);
        const route = routes.find(({ summary }) => summary && sameRoute(key, routeKey(lineCoordinates(summary), summary.lengthM)));
        const at = route && stopped(ride, route.summary!.lengthM);
        if (at !== undefined) return { ride, route: route!, at };
    }
}

/** Gives the cards of a ride the view from the saddle, in place of the view of an earlier end of it. */
export async function keepPicture({ key, summary }: RideRecord, view: ImageData, place: Coordinate): Promise<void> {
    const canvas = new OffscreenCanvas(view.width, view.height);
    canvas.getContext('2d')!.putImageData(view, 0, 0);
    for (const { id } of await indoor.photos(key)) await indoor.removePhoto(id);
    await addPhoto(indoor, key, await canvas.convertToBlob({ type: 'image/jpeg', quality: 0.9 }), { time: summary.start + summary.seconds, place });
    const [photo] = await indoor.photos(key);
    if (photo) await indoor.setCardPhoto(key, photo.id);
}
