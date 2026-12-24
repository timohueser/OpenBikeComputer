// @vitest-environment happy-dom
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { move, type Pose } from './camera';
import { Fingers, through, type Vec } from './fingers';

const WIDTH = 400, HEIGHT = 800;
let pose: Pose, fingers: Fingers, stop: AbortController;
/** The way to the land along a direction; level land at 0 m unless a test says otherwise. */
let reach: (way: Vec) => number | undefined;
const canvas = () => document.querySelector('canvas')!, onclick = vi.fn();

beforeEach(() => {
    vi.useFakeTimers({ toFake: ['requestAnimationFrame', 'performance'] });
    document.body.innerHTML = '<canvas></canvas>';
    Object.defineProperties(canvas(), { clientWidth: { value: WIDTH }, clientHeight: { value: HEIGHT } });
    stop = new AbortController();
    reach = way => way[2] < 0 ? pose.height / -way[2] : undefined;
    onclick.mockClear();
    fingers = new Fingers(canvas(), { pose: () => pose, moved: next => { pose = next; }, ground: () => 0, reach: async way => reach(way) }, stop.signal, onclick);
});
afterEach(() => { stop.abort(); vi.useRealTimers(); });

const finger = (type: string, pointerId: number, x: number, y: number, timeStamp = 0) => {
    const event = new PointerEvent(type, { clientX: x, clientY: y, pointerId, pointerType: 'touch' });
    Object.defineProperty(event, 'timeStamp', { value: timeStamp });
    canvas().dispatchEvent(event);
};
/** Two fingers about (200, 400) that start `from` pixels apart and end `to` pixels apart. */
const pinch = async (from: number, to: number, lifts = true) => {
    const spread = (type: string, span: number) => { finger(type, 1, 200 - span / 2, 400); finger(type, 2, 200 + span / 2, 400); };
    spread('pointerdown', from);
    await new Promise(done => setTimeout(done));
    spread('pointermove', to);
    if (lifts) spread('pointerup', to);
};
const frames = (count: number) => {
    for (let i = 0; i < count; i++) {
        vi.advanceTimersByTime(16);
        const steer = fingers.steer();
        if (steer) pose = move(pose, steer, 0.016, 0);
    }
};

it('looks around with one finger on the ground and in the air, and taps only without a drag', () => {
    for (const mode of ['walk', 'fly'] as const) {
        onclick.mockClear();
        pose = { east: 0, north: 0, heading: 90, pitch: 0, mode, height: 50 };
        finger('pointerdown', 1, 200, 400);
        finger('pointerup', 1, 203, 400, 100);
        expect(onclick).toHaveBeenCalledExactlyOnceWith(200, 400);
        finger('pointerdown', 1, 200, 400);
        finger('pointermove', 1, 240, 400, 10);
        expect(pose).toMatchObject({ east: 0, north: 0, height: 50, heading: 87 });
        finger('pointerup', 1, 240, 400, 200);
        expect(onclick).toHaveBeenCalledOnce();
    }
});

it('goes half the way to the land between two fingers that spread to twice their distance', async () => {
    pose = { east: 0, north: 0, heading: 0, pitch: -50, mode: 'fly', height: 400 };
    const [, north, up] = through(pose, 200, 400, WIDTH, HEIGHT);
    await pinch(100, 200);
    expect(pose.height).toBeCloseTo(200, 3);
    expect(pose.north).toBeCloseTo(north * 200 / -up, 3);
    expect(pose).toMatchObject({ heading: 0, pitch: -50, mode: 'fly' });
});

it('gains height on the way back from a flat view, and keeps the place between the fingers in view', async () => {
    pose = { east: 0, north: 0, heading: 0, pitch: 0, mode: 'walk', height: 1.6 };
    reach = way => way[1] > 0 ? 500 : undefined;
    await pinch(200, 100);
    expect(pose.mode).toBe('fly');
    expect(pose.height).toBeCloseTo(1.6 + 500 * Math.sin(20 * Math.PI / 180), 3);
    expect(pose.pitch).toBeCloseTo(-Math.atan2(pose.height - 1.6, 500 - pose.north) * 180 / Math.PI, 3);
});

it('goes straight up in front of a mountain behind the eye, and the same way down again', async () => {
    pose = { east: 0, north: 0, heading: 0, pitch: -30, mode: 'fly', height: 400 };
    reach = way => way[1] > 0 ? 800 : 100;
    await pinch(200, 110, false);
    const { north } = pose;
    expect(north).toBeCloseTo(-70 * Math.cos(30 * Math.PI / 180), 3);
    finger('pointermove', 1, 160, 400);
    expect(pose.north).toBeCloseTo(north, 9);
    expect(pose.height).toBeGreaterThan(1000);
    finger('pointermove', 1, 100, 400);
    finger('pointermove', 2, 300, 400);
    expect(pose.height).toBeCloseTo(400, 3);
    expect(pose.north).toBeCloseTo(0, 3);
});

it('goes down from high above when the fingers hold the sky', async () => {
    pose = { east: 0, north: 0, heading: 0, pitch: -20, mode: 'fly', height: 15_000 };
    reach = () => undefined;
    await pinch(100, 101);
    expect(pose.height).toBeLessThan(15_000);
    expect(pose.height).toBeGreaterThan(14_000);
});

it('stands after a pinch that ends at the ground', async () => {
    pose = { east: 0, north: 0, heading: 0, pitch: -40, mode: 'fly', height: 30 };
    await pinch(50, 390);
    expect(pose).toMatchObject({ mode: 'walk', height: 1.6 });
});

it('flies level with the stick, and rises and lands with the lever', () => {
    pose = { east: 0, north: 0, heading: 0, pitch: -30, mode: 'walk', height: 1.6 };
    fingers.push([0, 0, 1]);
    frames(200);
    expect(pose).toMatchObject({ mode: 'fly', north: 0 });
    expect(pose.height).toBeGreaterThan(80);
    fingers.push([0, 1, 0]);
    frames(60);
    const { height } = pose;
    frames(60);
    expect(pose.height).toBeCloseTo(height, 0);
    expect(pose.north).toBeGreaterThan(200);
    fingers.push([0, 0, -1]);
    frames(400);
    expect(pose).toMatchObject({ mode: 'walk', height: 1.6 });
    fingers.push([0, 0, 0]);
    frames(60);
    expect(fingers.steer()).toBeUndefined();
});
