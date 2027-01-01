/** The rider on the way through the parts of a workout, and where on the road the hard ones lie. */
import { steadySpeed, type RideLine } from './ride';
import { isLimit, isSprint, isTest, thresholdOf, type Effort, type Part, type Plan } from './workouts';

/** A part of a workout on the road that is no rest, in metres from the start of the route. */
export interface Stretch { part: number; round: number; effort: Effort; from: number; to: number }
/** What the rider did in a round, without the rests in it. `target` is the mean of what it asked for, and `asked` the seconds that it asks for. */
export interface Round { number: number; effort: Effort; seconds: number; joules: number; target: number; asked: number }

const STEP_M = 10;
/** The rider's speed goes from what it is now to what the plan says in about this many seconds. */
const SETTLE_S = 15;
/** The ramp ends when the rider, over a few seconds, stays under this share of the step for so long. */
const WEAK = 0.9, WEAK_S = 10, SMOOTH_S = 3;
const MINUTE_S = 60;
/** A rider within this share of the target is on it, and stays so up to the second share: the display must not flicker at the edge. */
export const ON = 0.05, OFF = 0.075;

export class Intervals {
    /** The rounds that the rider has begun, in their order. */
    readonly rounds: Round[] = [];
    /** The number of the part from 0; past the last one the workout is over. */
    part = 0;
    /** The seconds of the part that are done. */
    done = 0;
    /** Whether the rider does what the part asks for. */
    on = false;
    private smooth?: number;
    private weak = 0;
    /** The joules of the ramp after each of its seconds. */
    private readonly trail = [0];
    private joules = 0;
    private seconds = 0;

    constructor(readonly plan: Plan, private began: number) {}

    get over(): boolean {
        return this.part >= this.plan.parts.length;
    }

    get now(): Part | undefined {
        return this.plan.parts[this.part];
    }

    /** What is left of the part, in seconds. */
    get left(): number {
        return this.over ? 0 : Math.max(0, this.plan.parts[this.part].seconds - this.done);
    }

    /** The threshold power that the rider showed in a test. */
    get threshold(): number | undefined {
        const { plan, rounds, trail } = this, twenty = rounds[0];
        if (plan.id === 'ramp') return thresholdOf('ramp', { minute: trail.reduce((best, sum, i) => i < MINUTE_S ? best : Math.max(best, (sum - trail[i - MINUTE_S]) / MINUTE_S), 0) });
        return twenty && twenty.seconds > twenty.asked * 0.98 ? thresholdOf(plan.id, { twenty: twenty.joules / twenty.seconds }) : undefined;
    }

    /** The rider has moved for `seconds` at `watts`, and is at `place` now. */
    step(seconds: number, watts: number, place: number): void {
        if (this.over) return;
        const { plan } = this, { effort, round: number, watts: target } = plan.parts[this.part];
        if (number && effort !== 'rest') {
            let round = this.rounds.at(-1);
            if (round?.number !== number) {
                const all = plan.parts.filter(part => part.round === number && part.effort !== 'rest'), asked = all.reduce((sum, part) => sum + part.seconds, 0);
                this.rounds.push(round = { number, effort, seconds: 0, joules: 0, asked, target: all.reduce((sum, part) => sum + part.watts * part.seconds, 0) / asked });
            }
            round.seconds += seconds;
            round.joules += watts * seconds;
            if (plan.id === 'ramp') this.climb(seconds, watts, target);
        }
        this.done += seconds;
        if (this.weak >= WEAK_S) this.stop(place);
        else if (this.left <= 0) this.next(place);
    }

    /** Holds the shown watts against the part. A limit has no watts that are too few, and a sprint none that are too many. */
    judge(watts: number): void {
        const { now, plan } = this;
        if (!now) return;
        const off = watts / now.watts - 1, room = this.on ? OFF : ON;
        this.on = (off > -room || isLimit(plan, now)) && (off < room || isSprint(plan, now));
    }

    /** Follows the rider up the ramp. */
    private climb(seconds: number, watts: number, target: number): void {
        this.smooth = this.smooth === undefined ? watts : this.smooth + (watts - this.smooth) * (1 - Math.exp(-seconds / SMOOTH_S));
        this.weak = this.smooth < target * WEAK ? this.weak + seconds : 0;
        this.joules += watts * seconds;
        this.seconds += seconds;
        while (this.trail.length <= this.seconds) this.trail.push(this.joules);
    }

    /** Ends the ramp: the rider has given all. The twenty minutes of a test begin again: two halves with a rest between them
     * show more than the rider can hold. Another workout waits for its rider. */
    stop(place: number): void {
        const { parts, id } = this.plan;
        if (!isTest(id) || !parts[this.part]?.round) return;
        if (id === 'twenty') {
            this.rounds.length = this.done = 0;
            this.began = place;
            return;
        }
        this.weak = 0;
        this.part = parts.length - 2;
        this.next(place);
    }

    /** Goes on to the next part, and from a round to what comes after it. */
    next(place: number): void {
        this.part++;
        this.done = 0;
        this.began = place;
    }

    skip(place: number): void {
        const { parts } = this.plan, round = parts[this.part]?.round;
        do this.next(place); while (round && parts[this.part]?.round === round);
    }

    /**
     * Where the parts lie that are no rest and that the rider is in or has before them, up to `within` metres ahead, for a rider
     * at `metres` with `speed` who then keeps to the plan; and where and when the last one ends. A part ends where the rider is
     * by then, so its end moves until the rider gets there.
     */
    ahead(line: RideLine, metres: number, speed: number, mass: number, within = Infinity): { stretches: Stretch[]; end: number; seconds: number } {
        const stretches: Stretch[] = [], { parts } = this.plan;
        let at = metres, seconds = 0;
        for (let part = this.part; part < parts.length && at < line.length && at < metres + within; part++) {
            const { effort, round, watts } = parts[part], from = part === this.part ? this.began : at;
            for (let left = part === this.part ? this.left : parts[part].seconds; left > 1e-6 && at < line.length && at < metres + within;) {
                const steady = Math.min(steadySpeed(watts, line.road(at), mass), line.limit(at) || 1);
                const v = Math.max(1, steady + (speed - steady) * Math.exp(-seconds / SETTLE_S)), step = Math.min(STEP_M, line.length - at, metres + within - at, left * v);
                at += step;
                seconds += step / v;
                left -= step / v;
            }
            if (effort !== 'rest') stretches.push({ part, round, effort, from, to: at });
        }
        return { stretches, end: at, seconds };
    }
}
