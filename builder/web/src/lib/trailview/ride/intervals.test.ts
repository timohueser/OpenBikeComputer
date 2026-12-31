import { describe, expect, it } from 'vitest';
import type { Coordinate } from '../../planner/geo';
import { Intervals, stepped, WORKOUTS, type Workout } from './intervals';
import { ride, RideLine } from './ride';

const FTP = 230, MASS = 85, NORTH = 111_195;
/** A straight road to the north over `heights`, one each kilometre. */
const road = (heights: number[]) => new RideLine(
    heights.map((_, i): Coordinate => [8, 47 + i * 1000 / NORTH]), heights.map((height, i) => ({ progress: i / (heights.length - 1), height })), heights.slice(1).map(() => 'Paved' as const));
const flat = road(Array(60).fill(500)), hilly = road(Array.from({ length: 60 }, (_, i) => 500 + 60 * (i % 6 < 3 ? i % 6 : 6 - i % 6)));
const short: Workout = { warm: { in: 's', much: 120 }, rounds: 3, hard: { in: 's', much: 60 }, share: 110, rest: { in: 's', much: 45 } };

/** Rides the workout as the physics have it, with `power` in shares of the plan, and gives the time and the place of each change. */
function rideIt(line: RideLine, workout: Workout, power = 1, look: (intervals: Intervals, metres: number, speed: number, seconds: number) => void = () => {}) {
    const intervals = new Intervals(workout, 0), changes: { seconds: number; metres: number; hard: boolean }[] = [];
    let metres = 0, speed = 0, hard = false;
    for (let t = 0; t < 6000 && !intervals.over; t += 0.1) {
        const watts = (intervals.hard ? workout.share / 100 : 0.55) * FTP * power;
        speed = Math.min(ride(speed, watts, line.road(metres), MASS, 0.1), line.limit(metres));
        metres += speed * 0.1;
        intervals.step(0.1, speed * 0.1, watts, metres);
        if (intervals.hard !== hard) changes.push({ seconds: t, metres, hard: (hard = intervals.hard) });
        look(intervals, metres, speed, t);
    }
    return { intervals, changes };
}

describe('Intervals', () => {
    it('keeps to its times on any road, and gives the watts of each hard stretch', () => {
        for (const line of [flat, hilly]) {
            const { intervals, changes } = rideIt(line, short);
            expect(changes.map(({ seconds }) => Math.round(seconds))).toEqual([120, 180, 225, 285, 330, 390]);
            expect(intervals.rounds).toHaveLength(3);
            for (const { seconds, joules } of intervals.rounds) expect(joules / seconds).toBeCloseTo(1.1 * FTP);
        }
    });

    it('keeps to its distances', () => {
        const { intervals, changes } = rideIt(hilly, { ...short, hard: { in: 'm', much: 500 }, rest: { in: 'm', much: 300 } }), at = changes.map(({ metres }) => metres);
        expect([changes.length, intervals.over]).toEqual([6, true]);
        expect(changes[0].seconds).toBeCloseTo(120, 0);
        at.slice(1).forEach((metres, i) => expect(Math.abs(metres - at[i] - (i % 2 ? 300 : 500))).toBeLessThan(2));
    });

    it('lays each hard stretch where the rider gets to, and more exactly the nearer it is', () => {
        for (const power of [1, 0.85]) {
            const guesses: { left: number; to: number }[] = [];
            const { changes } = rideIt(hilly, short, power, (intervals, metres, speed) => {
                if (intervals.number === 2 && intervals.hard) guesses.push({ left: intervals.left.much, to: intervals.ahead(hilly, metres, speed, FTP, MASS).stretches[0].to });
            });
            const { metres } = changes[3];
            for (const { left, to } of guesses) expect(Math.abs(to - metres)).toBeLessThan(2 + (power === 1 ? 0.6 : 1.5) * left);
        }
    });

    it('shows the whole workout before the ride, and no more of it than the road has', () => {
        const whole = new Intervals(WORKOUTS[0], 1000).ahead(flat, 1000, 0, FTP, MASS);
        expect(whole.stretches).toHaveLength(4);
        expect(whole.seconds).toBeCloseTo(10 * 60 + 4 * 240 + 3 * 180, 0);
        expect(whole.stretches[0].from).toBeGreaterThan(4500);
        const cut = new Intervals(WORKOUTS[0], 50_000).ahead(flat, 50_000, 0, FTP, MASS);
        expect(cut.stretches.length).toBeLessThan(3);
        expect(cut.end).toBeCloseTo(flat.length);
    });

    it('has a result for a hard stretch that the rider left out while standing', () => {
        const intervals = new Intervals(short, 0);
        for (let i = 0; i < 3; i++) intervals.next(0);
        expect([intervals.hard, intervals.number, intervals.rounds]).toEqual([true, 2, []]);
        intervals.step(1, 8, 250, 8);
        expect(intervals.rounds).toEqual([{ seconds: 0, metres: 0, joules: 0 }, { seconds: 1, metres: 8, joules: 250 }]);
    });

    it('lays a long stretch no farther ahead than it is asked to', () => {
        const long = new Intervals({ ...short, warm: { in: 's', much: 0 }, hard: { in: 'm', much: 20_000 } }, 1000);
        const { stretches: [{ from, to }] } = long.ahead(flat, 1000, 8, FTP, MASS, 4000);
        expect([from, to]).toEqual([1000, 5000]);
        expect(long.ahead(flat, 1000, 8, FTP, MASS, 4001).stretches[0].to).toBe(5001);
        expect(long.ahead(flat, 1000, 8, FTP, MASS).stretches[0].to).toBeCloseTo(21_000);
    });

    it('starts hard at once without a warm-up, and goes on to the next part when the rider says so', () => {
        const intervals = new Intervals({ ...short, warm: { in: 's', much: 0 } }, 0);
        expect([intervals.hard, intervals.number]).toEqual([true, 1]);
        intervals.next(40);
        expect([intervals.hard, intervals.number, intervals.left.much]).toEqual([false, 2, 45]);
        for (let i = 0; i < 4; i++) intervals.next(50);
        expect(intervals.over).toBe(true);
    });
});

describe('stepped', () => {
    it('goes in finer steps for a short time or distance, and back the same way', () => {
        const walk = (span: Parameters<typeof stepped>[0], by: 1 | -1, times: number) => Array.from({ length: times }, () => (span = stepped(span, by)).much);
        expect(walk({ in: 's', much: 90 }, 1, 5)).toEqual([105, 120, 150, 180, 210]);
        expect(walk({ in: 's', much: 210 }, -1, 5)).toEqual([180, 150, 120, 105, 90]);
        expect(walk({ in: 'm', much: 900 }, 1, 3)).toEqual([1000, 1500, 2000]);
        expect(walk({ in: 'm', much: 2000 }, -1, 3)).toEqual([1500, 1000, 900]);
        expect(stepped({ in: 's', much: 15 }, -1).much).toBe(15);
        expect(stepped({ in: 's', much: 60 }, -1, 0).much).toBe(45);
    });
});
