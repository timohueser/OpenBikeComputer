import { cleared, eyeAltitude, flySpeed, look, viewAxes, VFOV, WALK_EYE, type Pose, type Steer } from './camera';
import type { Camera, Pointer } from './controls';

export type Vec = [number, number, number];

const RAD = Math.PI / 180;
/** The way back of a pinch climbs at least this steeply, so it gains height. */
const BACK_CLIMB = Math.sin(20 * RAD);
/** The share of the free way behind the eye that a pinch goes back over: the land there is known only roughly. */
const CLEAR = 0.7;
/** A pinch ends at least this near to the land it holds, and at most this far from it. */
const NEAR_M = 3, FAR_M = 40_000;
/** The way to the sky, as a share of the height above the ground, and the least. */
const SKY = 4, LEAST_M = 40;
/** A finger that moves less, and lifts within TAP_MS, taps. */
const TAP_PX = 8, TAP_MS = 300;
/** The look runs on after a finger lifts, and slows down with this time constant in milliseconds. */
const COAST_MS = 325, COAST_END = 0.02;
/** A finger that rested this long before it lifted stops at once. */
const REST_MS = 60;
/** The stick at its end, in times the speed of the keys, and the time constant with which stick and lever take effect. */
const PACE = 2.5, EASE_MS = 110;
/** The lever changes the height by this share of it a second, and near the ground by that share of RISE_M. */
const RISE = 1.3, RISE_M = 4;
/** An eye that sinks lower than this above the land stands on it, and so does one whose pinch ends below PINCH_LAND_M. */
const LAND_M = 3, PINCH_LAND_M = 8;

/** The direction of the view through (x, y) of a screen of `width` × `height`, of length 1. */
export function through(pose: Pose, x: number, y: number, width: number, height: number): Vec {
    const { forward, right, up } = viewAxes(pose.heading, pose.pitch), scale = 2 * Math.tan(VFOV * RAD / 2) / height;
    const u = (x - width / 2) * scale, v = (height / 2 - y) * scale, length = Math.hypot(1, u, v);
    return forward.map((ahead, i) => (ahead + u * right[i] + v * up[i]) / length) as Vec;
}

/** The way back from a look along `ahead`: the opposite one, or a steeper climb. */
function backwards([east, north, up]: Vec): Vec {
    const climb = Math.max(BACK_CLIMB, -up), level = Math.sqrt(1 - climb * climb) / (Math.hypot(east, north) || 1);
    return [-east * level, -north * level, climb];
}

/** The line that two fingers move the eye on: to the land between them, or back from it. */
interface Pinch { from: Pose; z: number; span: number; ahead: Vec; distance: number; back: Vec; free: number }

/**
 * Touch. One finger looks around. Two fingers go to the land between them as they spread, and back from it as they close; they
 * keep it in view. The stick moves the eye level and the lever raises and lowers it: the ground is the lowest place.
 */
export class Fingers {
    private readonly fingers = new Map<number, [number, number]>();
    /** Undefined until the way to the land is known. */
    private pinch?: Pinch;
    private press?: { x: number; y: number; time: number };
    /** The last move of one finger: pixels a millisecond. */
    private speed = { x: 0, y: 0, time: 0 };
    /** The stick to the right and ahead, and the lever up, each from -1 to 1: where they are, and what takes effect now. */
    private pushed: Vec = [0, 0, 0];
    private eased: Vec = [0, 0, 0];
    private steered = 0;
    /** Ends the coast that runs. */
    private halt = () => {};

    constructor(private readonly element: HTMLElement, private readonly camera: Camera, signal: AbortSignal, onclick?: Pointer['onclick']) {
        const place = (event: PointerEvent): [number, number] => {
            const box = element.getBoundingClientRect();
            return [event.clientX - box.left, event.clientY - box.top];
        };
        const touch = (type: 'pointerdown' | 'pointermove' | 'pointerup' | 'pointercancel', heard: (event: PointerEvent) => void) =>
            element.addEventListener(type, event => { if (event.pointerType === 'touch') heard(event); }, { signal });
        signal.addEventListener('abort', () => this.halt());
        touch('pointerdown', event => {
            this.halt();
            element.setPointerCapture(event.pointerId);
            const [x, y] = place(event);
            this.press = this.fingers.size ? undefined : { x, y, time: event.timeStamp };
            this.fingers.set(event.pointerId, [x, y]);
            void this.take();
        });
        touch('pointermove', event => {
            const from = this.fingers.get(event.pointerId);
            if (!from) return;
            const to = place(event);
            if (this.press && Math.hypot(to[0] - this.press.x, to[1] - this.press.y) < TAP_PX) return;
            this.press = undefined;
            this.fingers.set(event.pointerId, to);
            if (this.fingers.size > 1) return this.both();
            const dt = Math.max(1, event.timeStamp - this.speed.time), x = to[0] - from[0], y = to[1] - from[1];
            this.speed = { x: (this.speed.x + x / dt) / 2, y: (this.speed.y + y / dt) / 2, time: event.timeStamp };
            this.turn(x, y);
        });
        const lift = (event: PointerEvent) => {
            const last = this.fingers.get(event.pointerId);
            if (!last || !this.fingers.delete(event.pointerId)) return;
            const { press, speed } = this;
            if (this.pinch && this.above() < PINCH_LAND_M) this.stand();
            this.press = undefined;
            void this.take();
            if (this.fingers.size) return;
            if (press && event.timeStamp - press.time < TAP_MS && event.type === 'pointerup') return onclick?.(...last);
            if (event.timeStamp - speed.time < REST_MS) this.coast(speed);
        };
        touch('pointerup', lift);
        touch('pointercancel', lift);
    }

    /** The stick to the right and ahead, and the lever up, each from -1 to 1. Zeros let them go. */
    push(to: Vec): void {
        this.pushed = to;
        this.camera.moved(this.camera.pose());
    }

    /** What the stick and the lever do in this frame. */
    steer(): Steer | undefined {
        const now = performance.now(), share = 1 - Math.exp(-Math.min(100, now - this.steered) / EASE_MS);
        this.steered = now;
        this.eased = this.eased.map((value, i) => value + (this.pushed[i] - value) * share) as Vec;
        if (this.pinch || Math.hypot(...this.eased) < 0.01) return undefined;
        const [right, ahead, up] = this.eased, pose = this.camera.pose(), above = this.above(), z = eyeAltitude(pose, this.camera.ground());
        if (pose.mode === 'walk' && up > 0 && z !== undefined) this.camera.moved({ ...pose, mode: 'fly', height: z });
        if (pose.mode === 'fly' && up < 0 && above < LAND_M) this.stand();
        // A little lean is a slow start, for small steps.
        const fast = PACE * Math.hypot(right, ahead);
        return { right: right * fast, ahead: ahead * fast, up: up * RISE * (Math.min(above, FAR_M) + RISE_M) / flySpeed(above), run: false };
    }

    private stand(): void {
        this.camera.moved({ ...this.camera.pose(), mode: 'walk', height: WALK_EYE });
    }

    /** One finger moved by (dx, dy). */
    private turn(dx: number, dy: number): void {
        this.camera.moved(look(this.camera.pose(), dx, dy, VFOV / this.element.clientHeight));
    }

    /** Two fingers hold the land between them once the way there, and the way behind the eye, are known. */
    private async take(): Promise<void> {
        this.pinch = undefined;
        this.speed = { x: 0, y: 0, time: 0 };
        if (this.fingers.size !== 2) return;
        const held = [...this.fingers.keys()], [x, y] = this.middle(), ahead = through(this.camera.pose(), x, y, this.element.clientWidth, this.element.clientHeight), back = backwards(ahead);
        const [distance, behind] = await Promise.all([this.camera.reach?.(ahead), this.camera.reach?.(back)]);
        const from = this.camera.pose(), z = eyeAltitude(from, this.camera.ground());
        if (z === undefined || held.length !== this.fingers.size || !held.every(id => this.fingers.has(id))) return;
        this.pinch = { from, z, span: this.span(), ahead, distance: distance ?? Math.min(FAR_M, Math.max(LEAST_M, SKY * this.above())), back, free: CLEAR * (behind ?? Infinity) };
    }

    private both(): void {
        if (!this.pinch) return;
        const { from, z, span, ahead, distance, back, free } = this.pinch;
        // Metres back from where the pinch began. Where land closes the way back, the eye goes straight up instead.
        const gone = Math.min(FAR_M, Math.max(NEAR_M, distance * span / this.span())) - distance, clear = Math.min(gone, free);
        const [east, north, up] = gone < 0 ? ahead.map(value => -value * gone) : [back[0] * clear, back[1] * clear, back[2] * clear + gone - clear];
        // The view tips as far as the land between the fingers sinks.
        const at = ahead.map(value => value * distance), elevation = Math.atan2(at[2] - up, Math.hypot(at[0] - east, at[1] - north));
        const pitch = gone < 0 ? from.pitch : Math.max(-89, from.pitch + elevation / RAD - Math.asin(ahead[2]) / RAD);
        this.camera.moved({ ...from, mode: 'fly', east: from.east + east, north: from.north + north, height: cleared(z + up, this.camera.ground()), pitch });
    }

    private coast(speed: { x: number; y: number }): void {
        let { x, y } = speed, last = performance.now(), on = true;
        this.halt = () => { on = false; };
        const next = (now: number) => {
            if (!on) return;
            const dt = Math.min(100, Math.max(0, now - last)), slower = Math.exp(-dt / COAST_MS);
            last = now;
            this.turn(x * dt, y * dt);
            x *= slower;
            y *= slower;
            if (Math.hypot(x, y) > COAST_END) requestAnimationFrame(next);
        };
        requestAnimationFrame(next);
    }

    private middle(): [number, number] {
        const [a, b] = [...this.fingers.values()];
        return [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
    }
    private span(): number {
        const [a, b] = [...this.fingers.values()];
        return Math.max(1, Math.hypot(b[0] - a[0], b[1] - a[1]));
    }

    private above(): number {
        const ground = this.camera.ground(), z = eyeAltitude(this.camera.pose(), ground);
        return z === undefined || ground === undefined ? Infinity : z - ground;
    }
}
