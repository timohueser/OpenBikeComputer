/** An earlier ride on the trainer that rides along. It is apart from `indoor.ts`, which the planner loads: this one reads files. */
import { initCore } from '../../core/bridge';
import type { RideRecord } from '../../library/records';
import { rideSamples } from '../../ride/samples';
import { indoor } from './indoor';

/** Where it was on the route at each second of its clock, which stands when the rider stands. */
export class Ghost {
    private constructor(private readonly metres: number[], private readonly seconds: number[]) {}

    /** Undefined with no file. One that cannot be read covers nothing. */
    static async of(ride: RideRecord): Promise<Ghost | undefined> {
        const { indoor: part, key } = ride, file = part && await indoor.rideFile(key);
        if (!file) return undefined;
        await initCore();
        const speeds = (await rideSamples(ride, file).catch(() => [])).map(({ speedMps }) => speedMps ?? 0);
        // A point for each second, with the speed along the route. The way between two points is shorter, most of all in bends.
        let at = part.from;
        const along = speeds.map((speed, i) => at += i && (speeds[i - 1] + speed) / 2);
        return new Ghost(along, along.map((_, i) => i));
    }

    /** Whether it rode over this point. */
    covers(at: number): boolean {
        return this.metres[0] <= at + 1 && this.metres.at(-1)! > at;
    }

    /** Where it is `seconds` after it passed `from`; it waits at its end. */
    at(from: number, seconds: number): number {
        return between(this.seconds, this.metres, between(this.metres, this.seconds, from) + seconds);
    }
}

/** The value of `ys` where the rising `xs` reach `x`. */
function between(xs: number[], ys: number[], x: number): number {
    let low = 0, high = xs.length - 1;
    if (x >= xs[high]) return ys[high];
    while (high - low > 1) {
        const middle = low + high >> 1;
        if (xs[middle] <= x) low = middle; else high = middle;
    }
    const share = Math.max(0, (x - xs[low]) / (xs[high] - xs[low] || 1));
    return ys[low] + share * (ys[high] - ys[low]);
}
