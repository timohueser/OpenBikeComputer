import { VFOV, type Pose } from './frame/camera';

/** A moving view rests this long after its last move: some frames of a slow drag get no move. */
export const REST_MS = 100;
/** Frames longer than this, in milliseconds, come from a browser that saves the battery or a computer that misses frames. */
const LONG_MS = 19;
/** In how many frames of this length a picture shows at most, from the one after the frame that draws it: fewer where 3 would leave too few pictures a second. */
export const showsAt = (frameMs: number) => frameMs > LONG_MS ? 2 : 3;
/** The share of the eye's height above the ground, and the metres, that a frame can move it, and the degrees that a frame can turn it, before the next frame shows another view. */
const CUT_SHARE = 0.5, CUT_M = 10, CUT_DEG = 30;
/** A move that changes by more than this from one frame to the next, as `sweep`, and by this share of itself is a jolt: a notch of a mouse wheel, a fast drag that stops. Frames that come unevenly change a steady move by less. */
const JOLT = 0.03, JOLT_SHARE = 0.5;
/** The most of a picture's half side that it holds beyond the view. */
const MARGIN = 1 / 6, RAD = Math.PI / 180;

/** Where a picture is drawn that later frames show: the pose, how much wider than the view it is, and in how many frames it shows. */
export interface Ahead { pose: Pose; wide: number; shows: number }

/** A move from one frame to the next, in metres and degrees. */
interface Step { east: number; north: number; height: number; heading: number; pitch: number }

const stepOf = (from: Pose, to: Pose): Step => ({
    east: to.east - from.east, north: to.north - from.north, height: to.height - from.height,
    heading: (to.heading - from.heading + 540) % 360 - 180, pitch: to.pitch - from.pitch,
});
const metres = ({ east, north, height }: Step) => Math.hypot(east, north, height);

/** How far the edge of a picture moves in a step, as a share of its half side: the turn, most in the corners, and the ground there, which lies some 45 degrees down. */
function sweep(step: Step, above: number, aspect: number): number {
    const half = VFOV / 2 * RAD, side = Math.tan(half) * Math.min(1, aspect);
    return ((Math.abs(step.heading) + Math.abs(step.pitch)) * RAD / Math.cos(half) + metres(step) / Math.max(1, above) / 2) * (side + 1 / side);
}

/**
 * The picture for the next frames, `most` or fewer, if the view goes on as it came from `before` in the last frame: wide enough at an
 * `aspect` to hold the view of each. `above` is the eye's height above the ground. Undefined where the view jumped, and
 * where it moves otherwise than from `earlier` to `before`, the frame before: nobody knows then how it goes on.
 * Drawn from the middle of its frames, a picture is as sharp in the first as in the last. A faster move leaves it fewer
 * frames, and the fastest draws each one: past MARGIN the picture would not hold their view.
 */
export function onward(earlier: Pose, before: Pose, pose: Pose, above: number, aspect: number, most: number): Ahead | undefined {
    const step = stepOf(before, pose), last = stepOf(earlier, before), { east, north, height, heading, pitch } = step;
    if (before.mode !== pose.mode || metres(step) > CUT_M + CUT_SHARE * above || Math.max(Math.abs(heading), Math.abs(pitch)) > CUT_DEG) return undefined;
    const change = { east: east - last.east, north: north - last.north, height: height - last.height, heading: heading - last.heading, pitch: pitch - last.pitch };
    if (sweep(change, above, aspect) > JOLT + JOLT_SHARE * sweep(last, above, aspect)) return undefined;
    const swept = sweep(step, above, aspect), shows = Math.min(most, Math.floor(1 + 2 * MARGIN / swept));
    if (shows < 2) return undefined;
    // In steps: from the frame that draws the picture to the middle of its frames, and from there to the last.
    const middle = (shows + 1) / 2, reach = (shows - 1) / 2;
    return {
        shows,
        pose: {
            ...pose, east: pose.east + middle * east, north: pose.north + middle * north, height: pose.height + middle * height,
            heading: pose.heading + middle * heading, pitch: Math.min(89, Math.max(-89, pose.pitch + middle * pitch)),
        },
        wide: 1 / (1 - reach * swept),
    };
}
