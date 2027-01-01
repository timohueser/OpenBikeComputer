/** The rider ahead in a workout: how far ahead they are, and how they hold themselves. They ride the watts that the workout asks for. */
import type { Intervals } from './intervals';
import { ride, type Road } from './ride';
import { isLimit, isSprint } from './workouts';

/** Metres from the eye to their rear wheel: on the wheel, as near as a rider gets, and as far as they ride away. */
export const WHEEL_M = 3.6;
const NEAR_M = 2.9, FAR_M = 40;
/** Up to this far the rider is still on the wheel, and has to get back to within this after a sprint. */
export const LOST_M = 8, BACK_M = 6;
/** They come back to the rider's wheel by this share of the way each second, and no faster than this in m/s. */
const RETURN = 0.25, FASTEST = 3, SETTLE_S = 0.6;
/** In a sprint they jump this far ahead in the first share of its time. A rider on target takes it back in the second share. */
const JUMP_M = 11, JUMP = 0.22, CATCH = 0.6;
/** Below this speed in m/s they put a foot down, and at the second one they stand. */
const SLOW = 1.8, STAND = 0.35;
/** Turns of the crank a minute. A trained rider keeps the legs quick at low watts too, and takes an easier gear. */
export const CADENCE = { easy: 88, work: 92, sprint: 116 };
/** The seconds of the count before a hard part. */
export const COUNT_S = 5;

/** How a rider holds themselves: the hip in metres, the slope of the back in degrees, the right hand, how much the bike rocks, the chin and the elbows. */
export interface Pose { hip: readonly number[]; hand: readonly number[]; back: number; rock: number; chin: number; out: number }
export const POSES = {
    sit: { hip: [0, -0.19, 1], back: 49, hand: [0.12, 0.475, 0.958], rock: 0.1, chin: 0.07, out: 0.35 },
    seat: { hip: [0, -0.185, 1], back: 40, hand: [0.208, 0.565, 0.97], rock: 0.35, chin: 0.05, out: 0.4 },
    low: { hip: [0, -0.165, 1], back: 29, hand: [0.222, 0.555, 0.85], rock: 0.6, chin: 0.03, out: 0.55 },
    stand: { hip: [0, 0.03, 1.05], back: 49, hand: [0.208, 0.57, 0.98], rock: 2.4, chin: 0.04, out: 0.7 },
} satisfies Record<string, Pose>;

export class Leader {
    gap = WHEEL_M;
    /** The angles of the crank and of the wheels, in radians, and of the head, where a look back is below 0. */
    crank = 0.6;
    wheels = 0;
    look = 0;
    pose: Pose = POSES.sit;
    /** The share of the way from riding to a foot on the ground. */
    foot = 1;
    /** The rear light, 0 to 1. */
    light = 0.3;
    /** Metres to the right of the rider's way: nobody rides on a rail. */
    weave = 0;
    /** Metres a second. */
    speed = 0;
    /** Seconds of work, and those of them on the wheel; the sprints, and those that the rider got back from. */
    readonly tally = { work: 0, kept: 0, sprints: 0, back: 0 };
    private rpm = CADENCE.easy;
    private time = 0;
    private part = -1;
    private sprinting = false;

    /** Moves on by `dt` seconds beside a rider at `speed` who shows `watts` on `road`, where the bends let nobody go faster than `limit`. */
    step(dt: number, intervals: Intervals, { speed, watts, road, mass, limit }: { speed: number; watts: number; road: Road; mass: number; limit: number }): void {
        const { plan, now, on, done, left } = intervals, sprint = !!now && isSprint(plan, now), capped = !now || isLimit(plan, now), works = !!now && now.effort !== 'rest', { tally } = this;
        if (this.part !== intervals.part) this.turnTo(intervals, sprint);
        this.time += dt;
        // Off the target they ride on at their own watts. Else they keep to the rider, whatever the road does.
        if (works && !sprint && !on) this.speed = Math.min(ride(this.speed, now.watts, road, mass, dt), limit);
        else {
            const want = sprint
                ? done < now.seconds * JUMP ? JUMP_M / (JUMP * now.seconds) : this.gap > WHEEL_M ? -JUMP_M / (CATCH * now.seconds) * Math.max(-1, 1 + 4 * Math.min(0, watts / now.watts - 1)) : 0
                : Math.max(-FASTEST, Math.min(FASTEST, (WHEEL_M - this.gap) * RETURN));
            const rate = Math.max(-FASTEST, Math.min(FASTEST, this.speed - speed));
            this.speed = speed + rate + (want - rate) * (1 - Math.exp(-dt / SETTLE_S));
        }
        const gap = this.gap + (this.speed - speed) * dt * Math.min(1, speed / 3);
        this.gap = Math.max(NEAR_M, Math.min(FAR_M, gap));
        if (gap !== this.gap) this.speed = speed;
        if (works && speed > STAND) {
            tally.work += dt;
            if (this.gap <= LOST_M) tally.kept += dt;
        }
        const next = plan.parts[intervals.part + 1], counts = left <= COUNT_S && !!next && next.effort !== 'rest' && (!works || capped);
        const kick = works && now.effort === 'hard' && done < 4 && left > 10 && !plan.test;
        const pose = counts ? left < 1.3 ? 'stand' : 'low' : !works ? 'sit' : sprint || kick ? 'stand' : now.effort === 'hard' || now.effort === 'out' ? 'low' : 'seat';
        const glance = this.gap > 11 && !sprint ? this.time % 4.5 < 1.3 : !works && done > 0.8 && done < 2.3 && intervals.part > 0;
        this.hold(dt, speed < STAND ? 0 : this.speed, pose, { rpm: sprint ? CADENCE.sprint : works ? CADENCE.work : CADENCE.easy, look: glance ? -1.05 : 0, light: counts ? left % 1 > 0.55 ? 1 : 0.04 : 0.3 });
    }

    private turnTo({ part }: Intervals, sprint: boolean): void {
        if (this.sprinting && this.gap <= BACK_M) this.tally.back++;
        if (sprint) this.tally.sprints++;
        this.sprinting = sprint;
        this.part = part;
    }

    private hold(dt: number, speed: number, pose: keyof typeof POSES, aim: { rpm: number; look: number; light: number }): void {
        const to = (from: number, goal: number, rate: number) => goal + (from - goal) * Math.exp(-dt * rate), mix = (from: readonly number[], goal: readonly number[], rate: number) => from.map((v, i) => to(v, goal[i], rate)), goal = POSES[pose], { back, rock, chin, out, hip, hand } = this.pose;
        this.pose = { back: to(back, goal.back, 3.2), rock: to(rock, goal.rock, 3.2), chin: to(chin, goal.chin, 3.2), out: to(out, goal.out, 3.2), hip: mix(hip, goal.hip, 3.2), hand: mix(hand, goal.hand, 3.6) };
        this.look = to(this.look, aim.look, 5);
        this.light = to(this.light, aim.light, 22);
        // The foot follows the speed and no clock: no frame comes after the one in which the ride stands.
        const slow = Math.max(0, Math.min(1, (SLOW - speed) / (SLOW - STAND)));
        this.foot = slow * slow * (3 - 2 * slow);
        this.weave = (0.05 * Math.sin(this.time * 0.7) + 0.03 * Math.sin(this.time * 1.9)) * (1 - this.foot);
        this.rpm = to(this.rpm, aim.rpm, 2);
        // Nobody turns the legs like a clock.
        const turns = this.rpm * (1 + 0.025 * Math.sin(this.time * 0.55) + 0.015 * Math.sin(this.time * 1.7));
        this.crank = (this.crank + turns / 60 * 2 * Math.PI * dt * (1 - this.foot)) % (2 * Math.PI);
        this.wheels = (this.wheels + Math.max(0, speed) / 0.34 * dt) % (2 * Math.PI);
    }
}
