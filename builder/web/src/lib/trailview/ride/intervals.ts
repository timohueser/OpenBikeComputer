/** Interval training on a route: hard stretches of a set time or distance with easy riding before and between them, laid on the road where the rider will be. */
import { steadySpeed, type RideLine } from './ride';

/** A length in seconds or in metres. */
export interface Span { in: 's' | 'm'; much: number }
/** Easy riding first, then `rounds` hard stretches at `share` percent of the threshold power, with a rest between two of them. */
export interface Workout { warm: Span; rounds: number; hard: Span; share: number; rest: Span }
/** A hard stretch on the road, in metres from the start of the route. */
export interface Stretch { from: number; to: number }
/** What the rider did in a hard stretch. */
export interface Round { seconds: number; metres: number; joules: number }

const minutes = (much: number): Span => ({ in: 's', much: 60 * much });
/** Common sessions. A percentage follows the power levels of Coggan: about 95 % holds for 20 minutes, 110 % for 4 and 120 % for one. */
export const WORKOUTS: readonly Workout[] = [
    { warm: minutes(10), rounds: 4, hard: minutes(4), share: 108, rest: minutes(3) },
    { warm: minutes(10), rounds: 3, hard: minutes(10), share: 98, rest: minutes(5) },
    { warm: minutes(10), rounds: 2, hard: minutes(20), share: 94, rest: minutes(5) },
    { warm: minutes(10), rounds: 10, hard: minutes(1), share: 120, rest: minutes(1) },
    { warm: minutes(10), rounds: 5, hard: { in: 'm', much: 1000 }, share: 108, rest: minutes(2) },
];
/** What the fields take: the lowest and the highest value, in rounds, percent, seconds and metres. */
export const LIMITS = { rounds: [1, 20], share: [50, 200], s: [15, 3600], m: [100, 20_000] } as const;
/** The next value of a time or a distance after a press of its key: finer steps for a short one. */
export function stepped({ in: unit, much }: Span, by: 1 | -1, low: number = LIMITS[unit][0]): Span {
    const size = (at: number) => (unit === 's' ? (at < 120 ? 15 : at < 300 ? 30 : at < 1200 ? 60 : 300) : at < 1000 ? 100 : at < 5000 ? 500 : 1000);
    const step = size(by > 0 ? much : much - 1), next = by > 0 ? Math.floor(much / step + 1) * step : Math.ceil(much / step - 1) * step;
    return { in: unit, much: Math.max(low, Math.min(LIMITS[unit][1], next)) };
}

/** The share of the threshold power that the easy parts are reckoned with. */
const EASY = 0.55;
const STEP_M = 10;
/** The rider's speed goes from what it is now to what the plan says in about this many seconds. */
const SETTLE_S = 15;

/** The rider on the way through a workout. */
export class Intervals {
    /** Up to the last hard stretch that was ridden; one that was left out before it is all zeros. */
    readonly rounds: Round[] = [];
    /** The part that the rider is in: 0 is the warm-up and an odd one is hard. After the last hard one the workout is over. */
    private part = 0;
    /** What the rider has done of the part, in its unit, and the place where it began. */
    private done = 0;

    constructor(readonly workout: Workout, private began: number) {
        if (workout.warm.much <= 0) this.next(began);
    }

    get over(): boolean {
        return this.part >= 2 * this.workout.rounds;
    }

    get hard(): boolean {
        return this.part % 2 === 1;
    }

    /** The number of the hard stretch that the rider is in, or of the next one. */
    get number(): number {
        return Math.floor(this.part / 2) + 1;
    }

    /** What is left of the part. */
    get left(): Span {
        const span = this.span(this.part);
        return { in: span.in, much: Math.max(0, span.much - this.done) };
    }

    /** The rider has moved for `seconds` and `metres` at `watts`, and is at `place` now. */
    step(seconds: number, metres: number, watts: number, place: number): void {
        if (this.over) return;
        if (this.hard) {
            while (this.rounds.length < this.number) this.rounds.push({ seconds: 0, metres: 0, joules: 0 });
            const round = this.rounds[this.number - 1];
            round.seconds += seconds;
            round.metres += metres;
            round.joules += watts * seconds;
        }
        this.done += this.left.in === 's' ? seconds : metres;
        if (this.left.much <= 0) this.next(place);
    }

    /** Goes on to the next part. */
    next(place: number): void {
        this.part++;
        this.done = 0;
        this.began = place;
    }

    /**
     * Where the hard stretches lie that the rider is in or has before them, up to `within` metres ahead, for a rider at
     * `metres` with `speed` who then keeps to the plan; and where and when the last one ends. A stretch of a set time
     * ends where the rider is by then, so its end moves until the rider gets there.
     */
    ahead(line: RideLine, metres: number, speed: number, ftp: number, mass: number, within = Infinity): { stretches: Stretch[]; end: number; seconds: number } {
        const stretches: Stretch[] = [], { rounds, share } = this.workout;
        let at = metres, seconds = 0;
        for (let part = this.part; part < 2 * rounds && at < line.length && at < metres + within; part++) {
            const hard = part % 2 === 1, span = part === this.part ? this.left : this.span(part), from = part === this.part ? this.began : at;
            for (let left = span.much; left > 1e-6 && at < line.length && at < metres + within;) {
                const steady = Math.min(steadySpeed((hard ? share / 100 : EASY) * ftp, line.road(at), mass), line.limit(at) || 1);
                const v = Math.max(1, steady + (speed - steady) * Math.exp(-seconds / SETTLE_S)), step = Math.min(STEP_M, line.length - at, metres + within - at, span.in === 'm' ? left : left * v);
                at += step;
                seconds += step / v;
                left -= span.in === 'm' ? step : step / v;
            }
            if (hard) stretches.push({ from, to: at });
        }
        return { stretches, end: at, seconds };
    }

    private span(part: number): Span {
        const { warm, hard, rest } = this.workout;
        return part === 0 ? warm : part % 2 ? hard : rest;
    }
}
