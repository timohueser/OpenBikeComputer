/** An earlier ride on the trainer that rides along. It is apart from `indoor.ts`, which the planner loads: this one reads files. */
import { initCore } from '../../core/bridge';
import type { RideRecord } from '../../library/records';
import { metres } from '../../library/summary';
import { rideSamples } from '../../ride/samples';
import { indoor } from './indoor';

/** Where it was on the route at each second of its moving time. */
export class Ghost {
    private constructor(private readonly metres: number[], private readonly seconds: number[]) {}

    /** Undefined when the file cannot be read. */
    static async of(ride: RideRecord): Promise<Ghost | undefined> {
        const { indoor: part, key } = ride, file = part && await indoor.rideFile(key);
        if (!file) return undefined;
        await initCore();
        const samples = await rideSamples(ride, file).catch(() => []), along: number[] = [], seconds: number[] = [];
        samples.forEach((sample, i) => {
            const last = samples[i - 1];
            along.push(i ? along[i - 1] + metres(last, sample) : 0);
            // A stop takes no time: the shown clock stands too.
            seconds.push(i ? seconds[i - 1] + (sample.segmentStart ? 1 : sample.timeS - last.timeS) : 0);
        });
        // The points are rounded, and lie on the side of the road and up to a second apart, so the way between them is not
        // the way along the route. The record has the two ends.
        const share = part.to - part.from, sum = along.at(-1);
        return sum ? new Ghost(along.map(at => part.from + share * at / sum), seconds) : undefined;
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
