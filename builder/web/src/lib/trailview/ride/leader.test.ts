import { describe, expect, it } from 'vitest';
import { Intervals } from './intervals';
import { BACK_M, Leader, LOST_M, WHEEL_M } from './leader';
import { ride } from './ride';
import { planOf, type WorkoutId } from './workouts';

const MASS = 85, road = { grade: 0, crr: 0.005, air: 0.2 };

/** Rides a workout behind the leader with `power` in shares of the plan, and looks at each step. */
function follow(id: WorkoutId, from: number, seconds: number, power: number | ((t: number) => number), look: (leader: Leader, intervals: Intervals, t: number) => void = () => {}) {
    const leader = new Leader(), intervals = new Intervals(planOf({ id, minutes: 45, own: {} }, 250), 0), dt = 1 / 30;
    while (intervals.part < from) intervals.next(0);
    let speed = 8, shown = intervals.now!.watts;
    for (let t = 0; t < seconds && !intervals.over; t += dt) {
        const watts = intervals.now!.watts * (typeof power === 'number' ? power : power(t));
        speed = ride(speed, watts, road, MASS, dt);
        shown += (watts - shown) * dt;
        intervals.step(dt, watts, 0);
        intervals.judge(shown);
        leader.step(dt, intervals, { speed, watts: shown, road, mass: MASS, limit: 30 });
        look(leader, intervals, t);
    }
    return leader;
}

describe('the rider ahead', () => {
    it('stays on the wheel of a rider who holds the target', () => {
        const { gap, tally } = follow('eights', 1, 120, 1);
        expect(gap).toBeCloseTo(WHEEL_M, 0);
        expect(tally.kept).toBeCloseTo(tally.work, 0);
    });

    it('rides away from a rider who is under the target, and comes back in the easy part', () => {
        let far = 0;
        const leader = follow('eights', 1, 560, t => t < 480 ? 0.85 : 1, ({ gap }) => far = Math.max(far, gap));
        expect(far).toBeGreaterThan(LOST_M);
        expect(far).toBeLessThanOrEqual(40);
        expect(leader.gap).toBeLessThan(LOST_M);
        expect(leader.tally.kept).toBeLessThan(leader.tally.work);
    });

    it('jumps in a sprint, and counts it when the rider is back on the wheel', () => {
        let far = 0;
        const back = follow('short', 1, 25, 1.1, ({ gap }) => far = Math.max(far, gap));
        expect(far).toBeGreaterThan(9);
        expect(back.gap).toBeLessThan(BACK_M);
        expect(back.tally).toMatchObject({ sprints: 1, back: 1 });
        expect(follow('short', 1, 25, 0.6).tally).toMatchObject({ sprints: 1, back: 0 });
    });

    it('moves with no jump, whatever the watts do', () => {
        let before: number | undefined;
        follow('spark', 0, 700, t => 1 + 0.6 * Math.sin(t / 7), ({ gap }) => {
            if (before !== undefined) expect(Math.abs(gap - before)).toBeLessThan(0.2);
            before = gap;
        });
    });

    it('counts the last seconds before a round with the rear light, and puts a foot down when the rider stops', () => {
        const lights: number[] = [];
        follow('eights', 2, 240, 1, (leader, intervals) => { if (intervals.part === 2 && intervals.left < 5) lights.push(leader.light); });
        const flashes = lights.filter((light, i) => light > 0.6 && (lights[i - 1] ?? 0) <= 0.6).length;
        expect(flashes).toBe(5);
        const leader = new Leader(), intervals = new Intervals(planOf({ id: 'eights', minutes: 45, own: {} }, 250), 0), state = { watts: 100, road, mass: MASS, limit: 30 };
        for (let i = 0; i < 90; i++) leader.step(1 / 30, intervals, { ...state, speed: 7 });
        expect(leader.foot).toBe(0);
        leader.step(1 / 30, intervals, { ...state, speed: 0 });
        expect(leader.foot).toBe(1);
    });
});
