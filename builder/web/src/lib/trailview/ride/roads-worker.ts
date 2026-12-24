// Finds the rider's side of the road and the streets about a stretch of the route, off the main thread.
import { decodedTile, DEEPEST, tileBudget } from '../stream/features';
import { Roads, tileRoads } from './roads';

/** The first message brings the route in world units and the side of the traffic. A tile comes with its body once, and the worker forgets a tile that a message does not name. */
export interface Ask { route?: Float64Array; left?: boolean; from: number; to: number; tiles: { x: number; y: number; body?: ArrayBuffer }[] }

let route: Float64Array = new Float64Array(0), left = false;
const tiles = new Map<string, ReturnType<typeof tileRoads>>();

self.onmessage = async ({ data }: MessageEvent<Ask>) => {
    if (data.route) [route, left] = [data.route, !!data.left];
    // Only the roads of a tile stay.
    tileBudget(0);
    const { from, to } = data, named = new Set<string>();
    for (const { x, y, body } of data.tiles) {
        const name = `${DEEPEST}/${x}/${y}`;
        named.add(name);
        if (body) await decodedTile(name, body).then(list => tiles.set(name, tileRoads(list, { level: DEEPEST, x, y })), error => console.warn(`Ride: the roads of ${name} do not read:`, error));
    }
    for (const name of tiles.keys()) if (!named.has(name)) tiles.delete(name);
    const roads = new Roads([...tiles.values()].flat()), lane = roads.lane(route, from, to, left), streets = roads.streets(route, from, to);
    self.postMessage({ from, lane, streets }, { transfer: [lane.buffer, ...streets.flatMap(({ xy, z, bank, half, limit }) => [xy.buffer, z.buffer, bank.buffer, half.buffer, limit.buffer])] });
};
