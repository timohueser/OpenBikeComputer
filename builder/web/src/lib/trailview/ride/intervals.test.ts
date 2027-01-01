import { describe, expect, it } from 'vitest';
import type { Coordinate } from '../../planner/geo';
import { Intervals } from './intervals';
import { ride, RideLine } from './ride';
import { planOf, type Effort, type Plan, type WorkoutId } from './workouts';

const FTP = 230, MASS = 85, NORTH = 111_195;
/** A straight road to the north over `heights`, one each kilometre. */
const road = (heights: number[]) => new RideLine(
    heights.map((_, i): Coordinate => [8, 47 + i * 1000 / NORTH]), heights.map((height, i) => ({ progress: i / (heights.length - 1), height })), heights.slice(1).map(() => 'Paved' as const));
const flat = road(Array(60).fill(500)), hilly = road(Array.from({ length: 60 }, (_, i) => 500 + 60 * (i % 6 < 3 ? i % 6 : 6 - i % 6)));
const part = (seconds: number, watts: number, effort: Effort, round = 0) => ({ seconds, watts, effort, round });
const made = (id: WorkoutId, minutes: 30 | 45 | 60 = 45) => planOf({ id, minutes, own: {} }, FTP);
/** Three rounds of a minute. */
const short: Plan = { ...made('eights'), rounds: 3, parts: [part(120, 115, 'rest'), part(60, 255, 'hard', 1), part(45, 115, 'rest'), part(60, 255, 'hard', 2), part(45, 115, 'rest'), part(60, 255, 'hard', 3)] };

/** Rides the workout as the physics have it, with `power` in shares of the plan, and gives the time and the place of each change. */
function rideIt(line: RideLine, plan: Plan, power: number | ((seconds: number) => number) = 1, look: (intervals: Intervals, metres: number, speed: number) => void = () => {}) {
    const intervals = new Intervals(plan, 0), changes: { seconds: number; metres: number }[] = [];
    let metres = 0, speed = 0;
    for (let t = 0; t < 6000 && !intervals.over; t += 0.1) {
        const watts = intervals.now!.watts * (typeof power === 'number' ? power : power(t)), before = intervals.part;
        speed = Math.min(ride(speed, watts, line.road(metres), MASS, 0.1), line.limit(metres));
        metres += speed * 0.1;
        intervals.step(0.1, watts, metres);
        if (intervals.part !== before) changes.push({ seconds: t, metres });
        look(intervals, metres, speed);
    }
    return { intervals, changes };
}

describe('Intervals', () => {
    it('keeps to its times on any road, and gives the watts of each round', () => {
        for (const line of [flat, hilly]) {
            const { intervals, changes } = rideIt(line, short);
            expect(changes.map(({ seconds }) => Math.round(seconds))).toEqual([120, 180, 225, 285, 330, 390]);
            expect(intervals.rounds.map(({ number, target, asked }) => [number, target, asked])).toEqual([[1, 255, 60], [2, 255, 60], [3, 255, 60]]);
            for (const { seconds, joules } of intervals.rounds) expect(joules / seconds).toBeCloseTo(255);
        }
    });

    it('lays each part where the rider gets to, and more exactly the nearer it is', () => {
        for (const power of [1, 0.85]) {
            const guesses: { left: number; to: number }[] = [];
            const { changes } = rideIt(hilly, short, power, (intervals, metres, speed) => {
                if (intervals.part === 3) guesses.push({ left: intervals.left, to: intervals.ahead(hilly, metres, speed, MASS).stretches[0].to });
            });
            const { metres } = changes[3];
            for (const { left, to } of guesses) expect(Math.abs(to - metres)).toBeLessThan(2 + (power === 1 ? 0.6 : 1.5) * left);
        }
    });

    it('shows the whole workout before the ride, and no more of it than the road has or than it is asked for', () => {
        const plan = made('eights'), { stretches, seconds } = new Intervals(plan, 1000).ahead(flat, 1000, 0, MASS);
        expect(stretches.map(({ round, effort }) => [round, effort])).toEqual([[1, 'hard'], [2, 'hard'], [3, 'hard']]);
        expect(seconds).toBeCloseTo(plan.parts.reduce((sum, { seconds }) => sum + seconds, 0), 0);
        expect(stretches[0].from).toBeGreaterThan(3000);
        const cut = new Intervals(plan, 50_000).ahead(flat, 50_000, 0, MASS);
        expect(cut.stretches.length).toBeLessThan(3);
        expect(cut.end).toBeCloseTo(flat.length);
        expect(new Intervals(made('light'), 1000).ahead(flat, 1000, 8, MASS, 4000).stretches).toEqual([{ part: 0, round: 1, effort: 'easy', from: 1000, to: 5000 }]);
    });

    it('counts a round of many parts once, without the rests in it, and skips all of it', () => {
        const plan = made('thirty', 30), intervals = new Intervals(plan, 0), { part: at } = (intervals.next(0), intervals);
        for (let i = 0; i < 45; i++) intervals.step(1, 270, i);
        expect(intervals.rounds).toEqual([{ number: 1, effort: 'hard', seconds: 30, joules: 8100, target: plan.parts[1].watts, asked: 390 }]);
        expect([intervals.part, plan.parts[intervals.part].round]).toEqual([at + 2, 1]);
        intervals.skip(50);
        expect(intervals.now!.round).toBe(0);
    });

    it('says "on it" within 5 %, and takes it back only past 7.5 %: a limit has no floor and a sprint no ceiling', () => {
        const on = (id: WorkoutId, at: number, ...watts: number[]) => {
            const plan = made(id), intervals = new Intervals(plan, 0);
            while (intervals.part < at) intervals.next(0);
            return watts.map(share => { intervals.judge(share * intervals.now!.watts); return intervals.on; });
        };
        expect(on('eights', 1, 0.94, 0.96, 0.93, 0.92, 0.94, 1.04, 1.07, 1.08)).toEqual([false, true, true, false, false, true, true, false]);
        expect(on('light', 0, 0.5, 1.04, 1.08)).toEqual([true, true, false]);
        expect(on('short', 1, 1.4, 0.9)).toEqual([true, false]);
    });

    it('ends the ramp when the rider has nothing left, and takes the threshold from the best minute', () => {
        const plan = made('ramp'), steps = plan.parts.filter(({ round }) => round);
        // Holds each step up to the tenth, and then no more than it.
        const { intervals, changes } = rideIt(flat, plan, t => t < 300 + 600 ? 1 : steps[9].watts * 0.8 / steps[Math.min(19, Math.floor((t - 300) / 60))].watts);
        expect(changes.find((_, i) => i > 10)!.seconds).toBeLessThan(925);
        expect(intervals.rounds.length).toBe(11);
        expect(intervals.threshold).toBe(Math.round(steps[9].watts * 0.75));
    });

    it('ends the ramp, and no other workout, when the rider stands', () => {
        for (const [id, parts] of [['ramp', 2], ['eights', 1]] as const) {
            const intervals = new Intervals(made(id), 0);
            intervals.next(0);
            intervals.step(1, 200, 5);
            intervals.stop(5);
            expect(intervals.plan.parts.length - intervals.part === 1).toBe(parts === 2);
        }
    });

    it('begins the twenty minutes of a test again when the rider stands in them', () => {
        const plan = made('twenty'), test = new Intervals(plan, 0);
        while (test.now!.round !== 1) test.next(0);
        test.step(600, 250, 3000);
        test.stop(3000);
        expect([test.now!.round, test.left]).toEqual([1, 1200]);
        test.step(600, 250, 6000);
        test.skip(6000);
        expect(test.threshold).toBeUndefined();
    });

    it('measures nothing in a twenty-minute test that the rider left', () => {
        const plan = made('twenty'), all = rideIt(flat, plan).intervals, left = new Intervals(plan, 0);
        expect(all.threshold).toBe(Math.round(0.95 * plan.parts[3].watts));
        while (left.now!.round !== 1) left.next(0);
        left.step(600, 250, 3000);
        left.skip(3000);
        expect(left.threshold).toBeUndefined();
    });
});
