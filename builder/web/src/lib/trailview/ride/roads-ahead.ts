/** Loads the roads about the rider as the ride goes on: the lane of the next kilometres, and the streets with traffic. */
import type { Coordinate } from '../../planner/geo';
import { worldPixel } from '../../planner/layers/mercator';
import { metresPerUnit } from '../frame/frame';
import { UNITS } from '../frame/space';
import { DEEPEST } from '../stream/features';
import type { FeatureTiles } from '../terrain/stamps';
import type { RideLine } from './ride';
import type { Street } from './roads';
import type { Ask } from './roads-worker';

/** The stretch about the rider, in metres before and after, and how far the rider goes before the next one loads. */
const BEHIND_M = 500, AHEAD_M = 3000, NEXT_M = 600;
/** The tiles this near to the rider load too: a street goes on beyond the route. */
const ABOUT_M = 1200;

/** The outlines of the countries of Europe that drive on the left, as longitudes and latitudes: the British Isles with Jersey and Guernsey, Malta and Cyprus. */
const LEFT_HAND: Coordinate[][] = [
    [[-11.5, 49], [-2, 49], [-2, 49.6], [-2.05, 49.8], [0.2, 50.15], [1.1, 50.65], [1.47, 51], [2.2, 51.6], [2.2, 61.1], [-11.5, 61.1]],
    [[14.1, 35.7], [14.7, 35.7], [14.7, 36.2], [14.1, 36.2]],
    [[32.2, 34.5], [34.7, 34.5], [34.7, 35.8], [32.2, 35.8]],
];
/** Whether the traffic at a place drives on the left. */
export const drivesLeft = ([x, y]: Coordinate) => LEFT_HAND.some(ring => ring.reduce((inside, [bx, by], i) => {
    const [ax, ay] = ring[(i || ring.length) - 1];
    return (ay > y) !== (by > y) && x < ax + (y - ay) / (by - ay) * (bx - ax) ? !inside : inside;
}, false));

export class RoadsAhead {
    private readonly worker = new Worker(new URL('./roads-worker.ts', import.meta.url), { type: 'module' });
    private readonly known = new Set<string>();
    private at = -Infinity;
    private busy = false;
    private closed = false;
    private sent = false;

    /** `onRoads` gets the streets about the rider; the line knows its lane by then. */
    constructor(private readonly tiles: FeatureTiles, private readonly line: RideLine, onRoads: (streets: Street[]) => void) {
        this.worker.onmessage = ({ data: { from, lane, streets } }: MessageEvent<{ from: number; lane: Float32Array; streets: Street[] }>) => {
            this.busy = false;
            line.keepTo(from, lane);
            onRoads(streets);
        };
    }

    /** Tells where the rider is, with each frame: most calls do nothing. */
    follow(metres: number): void {
        if (this.busy || Math.abs(metres - this.at) < NEXT_M) return;
        this.busy = true;
        this.at = metres;
        void this.ask(metres).catch((error: unknown) => {
            this.busy = false;
            if (!this.closed) console.warn('Ride: the roads do not load:', error);
        });
    }

    close(): void {
        this.closed = true;
        this.worker.terminate();
    }

    private async ask(metres: number): Promise<void> {
        const { line, known } = this, names = new Map<string, { x: number; y: number }>();
        const add = (x: number, y: number) => names.set(`${x}/${y}`, { x, y });
        for (let m = Math.max(0, metres - BEHIND_M); m <= Math.min(line.length, metres + AHEAD_M); m += 50) add(...tileAt(line.at(m)));
        const [x, y] = worldPixel(line.at(metres), UNITS), about = ABOUT_M / metresPerUnit(y), side = UNITS / 2 ** DEEPEST;
        for (const dx of [-about, about]) for (const dy of [-about, about]) add(Math.floor((x + dx) / side), Math.floor((y + dy) / side));
        const tiles: Ask['tiles'] = await Promise.all([...names].map(async ([name, tile]) => {
            // A tile that fails is a road less for now: the next stretch asks again.
            const body = known.has(name) ? undefined : await this.tiles(DEEPEST, tile.x, tile.y).catch(() => undefined);
            if (body) known.add(name);
            return { ...tile, body };
        }));
        if (this.closed) return;
        for (const name of known) if (!names.has(name)) known.delete(name);
        const ask: Ask = { from: line.index(metres - BEHIND_M), to: line.index(metres + AHEAD_M) + 1, tiles };
        if (!this.sent) [ask.route, ask.left, this.sent] = [line.world(), drivesLeft(line.at(0)), true];
        this.worker.postMessage(ask, tiles.flatMap(({ body }) => (body ? [body] : [])));
    }
}

const tileAt = (at: Coordinate): [number, number] => {
    const [x, y] = worldPixel(at, 2 ** DEEPEST);
    return [Math.floor(x), Math.floor(y)];
};
