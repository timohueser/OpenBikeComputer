import { VFOV, type Pose } from './frame/camera';
import { MIN_SCALE } from './resolve/targets';

/** What a view draws while it moves. At rest it draws as if it had never moved. */
export interface Motion {
    /** The render scale; the view's own when it is smaller. */
    scale: number;
    /** The frames that it shows a second; the budget's when it is smaller. */
    rate: number;
    /** The frames that it shows of one drawn picture, each as its own camera sees it (`Resolve.show`); 1 draws a picture for each frame. */
    shows: number;
}

/** A view that draws less while it moves rests this long after its last move: some frames of a slow drag get no move. */
export const REST_MS = 100;

/** The `moving`, `rate` and `shows` of an address; without them a moving view draws as a view at rest does. */
export function motionOf(search: string): Motion {
    const q = new URLSearchParams(search), number = (key: string, least: number, otherwise: number) => {
        const value = Number(q.get(key) ?? NaN);
        return value >= least ? value : otherwise;
    };
    return { scale: number('moving', MIN_SCALE, Infinity), rate: number('rate', 1, Infinity), shows: Math.round(number('shows', 1, 1)) };
}

/** The share of the eye's height above the ground, and the metres, that a frame can move it, and the degrees that a frame can turn it, before the next frame shows another view. */
const CUT_SHARE = 0.5, CUT_M = 10, CUT_DEG = 30;
/** The most of a picture's half side that it holds beyond the view. */
const MARGIN = 1 / 6, RAD = Math.PI / 180;

/** Where a picture is drawn that later frames show: the pose, and how much wider than the view it is. */
export interface Ahead { pose: Pose; wide: number }

/**
 * The picture for the next `shows` frames, if the view goes on as it came from `before` in the last frame: from the pose
 * in their middle, so that each shows it moved as little and as sharp as the others, and wide enough to hold the view of
 * each at an `aspect`. `above` is the eye's height above the ground. Undefined where the view did not move but jumped.
 */
export function onward(before: Pose, pose: Pose, above: number, aspect: number, shows: number): Ahead | undefined {
    const east = pose.east - before.east, north = pose.north - before.north, height = pose.height - before.height, far = Math.hypot(east, north, height);
    const heading = (pose.heading - before.heading + 540) % 360 - 180, pitch = pose.pitch - before.pitch;
    if (before.mode !== pose.mode || far > CUT_M + CUT_SHARE * above || Math.max(Math.abs(heading), Math.abs(pitch)) > CUT_DEG) return undefined;
    const middle = (shows + 1) / 2, half = VFOV / 2 * RAD, side = Math.tan(half) * Math.min(1, aspect);
    // How far the edge of a picture moves in a frame: the turn, most in the corners, and the ground there, which lies some 45 degrees down.
    const shift = (Math.abs(heading) + Math.abs(pitch)) * RAD / Math.cos(half) + far / above / 2;
    return {
        pose: {
            ...pose, east: pose.east + middle * east, north: pose.north + middle * north, height: pose.height + middle * height,
            heading: pose.heading + middle * heading, pitch: Math.min(89, Math.max(-89, pose.pitch + middle * pitch)),
        },
        wide: 1 / (1 - Math.min(MARGIN, (shows - 1) / 2 * shift * (side + 1 / side))),
    };
}
