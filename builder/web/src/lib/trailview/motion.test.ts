import { describe, expect, it } from 'vitest';
import { viewAxes, viewProjection, VFOV, type Pose } from './frame/camera';
import { onward, showsAt } from './motion';

const pose: Pose = { east: 100, north: 200, heading: 359, pitch: -12, mode: 'fly', height: 1500 };
const step = (at: Pose, by: Partial<Record<'east' | 'north' | 'heading' | 'pitch' | 'height', number>>, frames = 1): Pose =>
    Object.entries(by).reduce((to, [key, value]) => ({ ...to, [key]: to[key as 'east'] + frames * value }), at);

/** `onward` in a move that goes on evenly. */
const even = (before: Pose, to: Pose, aspect = 1.76, shows = 3) => onward(step(before, { east: before.east - to.east, north: before.north - to.north, height: before.height - to.height, heading: before.heading - to.heading, pitch: before.pitch - to.pitch }), before, to, 200, aspect, shows);

describe('onward', () => {
    it('answers the pose in the middle of the next frames, also past north', () => {
        const next = even(pose, { ...step(pose, { east: 2, height: -1 }), heading: 1 })!;
        expect(next.pose).toMatchObject({ east: 106, north: 200, height: 1497 });
        expect(((next.pose.heading % 360) + 360) % 360).toBeCloseTo(5);
    });

    it('draws a view that rests from its own pose, no wider', () => {
        expect(even(pose, pose)).toEqual({ pose, wide: 1, shows: 3 });
    });

    it('answers nothing for a jump, a cut in the heading and a change of the mode', () => {
        for (const to of [step(pose, { east: 500 }), step(pose, { heading: -90 }), { ...pose, mode: 'walk' as const }]) expect(even(pose, to)).toBeUndefined();
    });

    it('answers nothing for a notch of the wheel, nor for the frame after it, nor where a fast turn stops or goes back', () => {
        const notch = step(pose, { height: -50 }), turned = step(pose, { heading: 1.5 });
        for (const [earlier, before, to] of [[pose, pose, notch], [pose, notch, notch], [pose, turned, turned], [pose, turned, pose]]) expect(onward(earlier, before, to, 200, 1.76, 3)).toBeUndefined();
        expect(onward(notch, notch, notch, 200, 1.76, 3)).toBeDefined();
    });

    it('goes on through a slow drag whose moves come unevenly', () => {
        const moved = step(pose, { heading: 0.3 });
        expect(onward(pose, pose, moved, 200, 1.76, 3)).toBeDefined();
        expect(onward(pose, moved, moved, 200, 1.76, 3)).toBeDefined();
    });

    it('goes on through a walk whose frames come unevenly, and stops with it', () => {
        const walk = { ...pose, mode: 'walk' as const, height: 1.6 }, on = step(walk, { east: 0.15 });
        expect(onward(walk, on, step(on, { east: 0.21 }), 1.6, 1.76, 3)).toBeDefined();
        expect(onward(walk, on, on, 1.6, 1.76, 3)).toBeUndefined();
    });

    it('is wide enough to hold the view of each frame of a fast turn', () => {
        for (const shows of [2, 3]) for (const aspect of [1.76, 0.46]) for (const turn of [{ heading: 1.5 }, { pitch: 1 }, { heading: -1, pitch: 0.7 }]) {
            const now = step(pose, turn), next = even(pose, now, aspect, shows)!, m = viewProjection(next.pose.heading, next.pose.pitch, aspect, next.wide);
            for (let k = 1; k <= next.shows; k++) for (const [x, y] of [[-1, -1], [1, -1], [-1, 1], [1, 1]]) {
                const at = step(now, turn, k), { forward, right, up } = viewAxes(at.heading, at.pitch), tan = Math.tan(VFOV / 2 * Math.PI / 180);
                const ray = forward.map((v, i) => v + x * tan * aspect * right[i] + y * tan * up[i]), clip = [0, 1, 3].map(row => ray.reduce((sum, v, i) => sum + v * m[4 * i + row], 0));
                expect(Math.max(Math.abs(clip[0]), Math.abs(clip[1])) / clip[2], `${aspect} ${JSON.stringify(turn)} ${k}`).toBeLessThanOrEqual(1);
            }
        }
    });
});

describe('a picture', () => {
    it('shows in fewer frames the faster the view moves, and the fastest draws each one', () => {
        expect([0.05, 0.2, 0.4].map(share => even(pose, step(pose, { east: share * 200 }))?.shows)).toEqual([3, 2, undefined]);
        expect([1.2, 6, 10].map(heading => even(pose, step(pose, { heading }))?.shows)).toEqual([3, 2, undefined]);
    });
});

describe('showsAt', () => {
    it('shows a picture in three frames at 60 a second, and in two where the browser gives 30', () => {
        expect([0, 1000 / 60, 1000 / 50, 1000 / 30].map(showsAt)).toEqual([3, 3, 2, 2]);
    });
});
