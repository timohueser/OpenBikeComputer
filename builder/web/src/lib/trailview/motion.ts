import { VFOV, type Pose } from './frame/camera';

/** A moving view rests this long after its last move: some frames of a slow drag get no move. */
export const REST_MS = 100;
/** A picture serves the frame after the one that draws it, and the next. Drawn from between the two, it is equally sharp in both. */
const MIDDLE = 1.5;
/** The share of the eye's height above the ground, and the metres, that a frame can move it, and the degrees that a frame can turn it, before the next frame shows another view. */
const CUT_SHARE = 0.5, CUT_M = 10, CUT_DEG = 30;
/** The most of a picture's half side that it holds beyond the view. */
const MARGIN = 1 / 6, RAD = Math.PI / 180;

/** Where a picture is drawn that later frames show: the pose, and how much wider than the view it is. */
export interface Ahead { pose: Pose; wide: number }

/**
 * The picture for the next two frames, if the view goes on as it came from `before` in the last frame: wide enough at an
 * `aspect` to hold the view of both. `above` is the eye's height above the ground. Undefined where the view did not move
 * but jumped.
 */
export function onward(before: Pose, pose: Pose, above: number, aspect: number): Ahead | undefined {
    const east = pose.east - before.east, north = pose.north - before.north, height = pose.height - before.height, far = Math.hypot(east, north, height);
    const heading = (pose.heading - before.heading + 540) % 360 - 180, pitch = pose.pitch - before.pitch;
    if (before.mode !== pose.mode || far > CUT_M + CUT_SHARE * above || Math.max(Math.abs(heading), Math.abs(pitch)) > CUT_DEG) return undefined;
    const half = VFOV / 2 * RAD, side = Math.tan(half) * Math.min(1, aspect);
    // How far the edge of a picture moves in a frame: the turn, most in the corners, and the ground there, which lies some 45 degrees down.
    const shift = (Math.abs(heading) + Math.abs(pitch)) * RAD / Math.cos(half) + far / Math.max(1, above) / 2;
    return {
        pose: {
            ...pose, east: pose.east + MIDDLE * east, north: pose.north + MIDDLE * north, height: pose.height + MIDDLE * height,
            heading: pose.heading + MIDDLE * heading, pitch: Math.min(89, Math.max(-89, pose.pitch + MIDDLE * pitch)),
        },
        wide: 1 / (1 - Math.min(MARGIN, 0.5 * shift * (side + 1 / side))),
    };
}
