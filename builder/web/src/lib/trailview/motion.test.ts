import { describe, expect, it } from 'vitest';
import { viewAxes, viewProjection, VFOV, type Pose } from './frame/camera';
import { onward } from './motion';

const pose: Pose = { east: 100, north: 200, heading: 359, pitch: -12, mode: 'fly', height: 1500 };
const step = (at: Pose, by: Partial<Record<'east' | 'north' | 'heading' | 'pitch' | 'height', number>>, frames = 1): Pose =>
    Object.entries(by).reduce((to, [key, value]) => ({ ...to, [key]: to[key as 'east'] + frames * value }), at);

describe('onward', () => {
    it('answers the pose between the next two frames, also past north', () => {
        const next = onward(pose, { ...step(pose, { east: 2, height: -1 }), heading: 1 }, 200, 1.76)!;
        expect(next.pose).toMatchObject({ east: 105, north: 200, height: 1497.5 });
        expect(((next.pose.heading % 360) + 360) % 360).toBeCloseTo(4);
    });

    it('draws a view that rests from its own pose, no wider', () => {
        expect(onward(pose, pose, 200, 1.76)).toEqual({ pose, wide: 1 });
    });

    it('answers nothing for a jump, a cut in the heading and a change of the mode', () => {
        for (const to of [step(pose, { east: 500 }), step(pose, { heading: -90 }), { ...pose, mode: 'walk' as const }]) expect(onward(pose, to, 200, 1.76)).toBeUndefined();
    });

    it('is wide enough to hold the view of both frames of a fast turn', () => {
        for (const aspect of [1.76, 0.46]) for (const turn of [{ heading: 1.5 }, { pitch: 1 }, { heading: -1, pitch: 0.7 }]) {
            const now = step(pose, turn), next = onward(pose, now, 200, aspect)!, m = viewProjection(next.pose.heading, next.pose.pitch, aspect, next.wide);
            for (const k of [1, 2]) for (const [x, y] of [[-1, -1], [1, -1], [-1, 1], [1, 1]]) {
                const at = step(now, turn, k), { forward, right, up } = viewAxes(at.heading, at.pitch), tan = Math.tan(VFOV / 2 * Math.PI / 180);
                const ray = forward.map((v, i) => v + x * tan * aspect * right[i] + y * tan * up[i]), clip = [0, 1, 3].map(row => ray.reduce((sum, v, i) => sum + v * m[4 * i + row], 0));
                expect(Math.max(Math.abs(clip[0]), Math.abs(clip[1])) / clip[2], `${aspect} ${JSON.stringify(turn)} ${k}`).toBeLessThanOrEqual(1);
            }
        }
    });
});
