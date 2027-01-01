// The rider ahead in a workout: a training rider in plain kit on a road bike. The body is one mesh of stiff pieces, and
// each vertex has the number of its piece; `frames` bends the joints, so a pose costs one small buffer a frame.
import { cross, sub, type Vec } from './flat';
import { along } from './sculpt';
import { bone, placed, Skin, turned, unit, type Axes } from './skin';
import type { Pose } from '../ride/leader';

const C = {
    jersey: '#a9553a', band: '#ead9b4', seam: '#8a432d', bib: '#24272b', skin: '#c98d68', neck: '#bb7e5b', sock: '#ece5d2', shoe: '#2b2d30', sole: '#8d8a80',
    helmet: '#e9e3d2', vent: '#35383b', hair: '#4a3527', frame: '#2f5560', metal: '#9da1a3', dark: '#26282a', tyre: '#2d2c2b', lamp: '#e03222',
};
/** The pieces in their order, as `frames` gives them. The pedals, the legs and the arms are left, then right. */
export const PIECES = ['bike', 'back', 'front', 'crank', 'pedal', 'pedal', 'hips', 'trunk', 'neck', 'head', 'thigh', 'thigh', 'shank', 'shank', 'shoe', 'shoe', 'upper', 'upper', 'fore', 'fore'] as const;
type Piece = (typeof PIECES)[number];
export const PIECE_COUNT = PIECES.length;
/** The radius of a wheel, the places of the two and of the bottom bracket, the length of a crank, in metres. The origin lies on the road between the wheels. */
const WHEEL = 0.34, REAR: Vec = [0, -0.43, WHEEL], FRONT: Vec = [0, 0.6, WHEEL], BOTTOM: Vec = [0, 0, 0.28], CRANK = 0.17;
/** From the back of the rear wheel to the origin. */
export const BEHIND_M = WHEEL - REAR[1];
/** The rear light, which sits on the seat post. */
const LAMP: Vec = [0, -0.212, 0.845];
/** The middle of a shoe from the middle of the bike, and the ball of the foot before the ankle and the pedal under it. */
const TREAD = 0.125, BALL = 0.118, UNDER = 0.098;
/** How far the back bends from the hips to the neck in radians, over its length. */
const BEND = 0.62, SPINE = 0.5;
const THIGH = 0.43, SHANK = 0.41, UPPER = 0.29, FORE = 0.26;

/** A place on a straight trunk, moved to the bent one: the hips and the neck stay on its z axis, and the small of the back stands out. */
function bent([x, y, z]: Vec): Vec {
    const r = SPINE / BEND, a = (z / SPINE - 0.5) * BEND, half = r * Math.sin(BEND / 2);
    return [x, r * (Math.cos(BEND / 2) - Math.cos(a)) + y * Math.cos(a), (r * Math.sin(a) + half) * SPINE / (2 * half) - y * Math.sin(a)];
}

const SHAPES: Record<Piece, (s: Skin) => void> = {
    bike: s => {
        const tube = (from: Vec, to: Vec, colour: string, radius: number, end = radius) => s.bar([from, to], [radius, end], colour, 5);
        tube(BOTTOM, [0, -0.15, 0.8], C.frame, 0.017);
        tube([0, -0.15, 0.78], [0, 0.38, 0.84], C.frame, 0.016);
        tube(BOTTOM, [0, 0.42, 0.71], C.frame, 0.021);
        tube([0, 0.375, 0.87], [0, 0.425, 0.7], C.frame, 0.023);
        tube([0, -0.15, 0.78], [0, -0.19, 0.92], C.dark, 0.0135);
        s.bar([[0, 0.378, 0.86], [0, 0.372, 0.92], [0, 0.465, 0.935]], [0.018, 0.019, 0.017], C.dark, 6);
        for (const x of [-1, 1]) {
            tube([x * 0.02, -0.03, 0.28], [x * 0.066, -0.43, 0.34], C.frame, 0.011);
            tube([x * 0.014, -0.15, 0.77], [x * 0.066, -0.43, 0.34], C.frame, 0.009);
            tube([x * 0.05, 0.425, 0.7], [x * 0.055, 0.6, 0.34], C.frame, 0.014, 0.01);
            s.bar(([[0, 0.465, 0.935], [0.17, 0.465, 0.935], [0.2, 0.51, 0.935], [0.208, 0.555, 0.925], [0.215, 0.58, 0.88], [0.222, 0.56, 0.83], [0.23, 0.5, 0.81], [0.235, 0.43, 0.81]] as Vec[]).map(([w, y, z]): Vec => [x * w, y, z]), 0.0145, C.dark, 6);
            tube([x * 0.208, 0.53, 0.94], [x * 0.208, 0.605, 0.985], C.dark, 0.0175, 0.013);
        }
        s.loft([[-0.335, 0.064, 0.016, C.dark, 0.93], [-0.27, 0.07, 0.02, C.dark, 0.935], [-0.2, 0.048, 0.019, C.dark, 0.93], [-0.1, 0.022, 0.016, C.dark, 0.928], [-0.05, 0.018, 0.013, C.dark, 0.926]], 10, { at: ([x, z, y]) => [x, y, z] });
        s.glow = true;
        s.box([-0.019, LAMP[1] - 0.012, LAMP[2] - 0.024], [0.019, LAMP[1] + 0.02, LAMP[2] + 0.024], C.lamp);
        s.glow = false;
        // The sprockets and the gear under them.
        s.plate([[0.05, 0, C.metal], [0.03, 0.022, C.metal], [0, 0.022, C.metal]], [[0, 1, 0], [0, 0, 1], [1, 0, 0], [0.022, REAR[1], REAR[2]]], 10);
        tube([0.055, -0.43, 0.3], [0.05, -0.41, 0.2], C.dark, 0.015);
    },
    back: wheel, front: wheel,
    crank: s => {
        s.plate([[0.095, 0, C.dark], [0.095, 0.005, C.metal], [0, 0.005, C.metal]], [[0, 1, 0], [0, 0, 1], [1, 0, 0], [0.045, 0, 0]], 14);
        for (const x of [-1, 1]) {
            s.bar([[x * 0.066, 0, 0.0], [x * 0.073, 0, -x * CRANK * 1.06]], [0.019, 0.014], C.metal, 5);
            s.bar([[x * 0.073, 0, -x * CRANK], [x * TREAD, 0, -x * CRANK]], 0.008, C.metal, 5);
        }
        s.bar([[-0.07, 0, 0], [0.07, 0, 0]], 0.018, C.dark, 6);
    },
    pedal: s => s.box([-0.036, -0.03, -0.012], [0.04, 0.034, 0.01], C.metal),
    // The y axis of the hips and of the trunk points to the belly.
    hips: s => {
        s.loft([[-0.11, 0.1, 0.085, C.bib, 0.01], [-0.06, 0.148, 0.112, C.bib, -0.004], [0, 0.15, 0.11, C.bib, -0.006], [0.05, 0.13, 0.09, C.bib, 0]], 10, { square: 2.2 });
        for (const x of [-0.07, 0.07]) s.ball([0.08, 0.08, 0.085], C.bib, [x, -0.04, -0.055], 8, 5);
    },
    trunk: s => {
        s.loft([
            [-0.012, 0.154, 0.119, C.seam, -0.006], [0, 0.153, 0.117, C.jersey, -0.006], [0.06, 0.145, 0.105, C.jersey], [0.12, 0.139, 0.1, C.jersey, -0.006], [0.2, 0.146, 0.106, C.jersey, -0.014], [0.27, 0.16, 0.111, C.jersey, -0.02], [0.312, 0.17, 0.112, C.band, -0.022],
            [0.352, 0.178, 0.11, C.jersey, -0.022], [0.395, 0.18, 0.101, C.jersey, -0.017], [0.43, 0.157, 0.09, C.jersey, -0.01], [0.465, 0.116, 0.075, C.jersey, 0], [0.5, 0.07, 0.062, C.seam, 0.008],
        ], 12, { square: 2.35, at: bent });
        // Three pockets on the small of the back.
        for (const x of [-0.068, 0, 0.068]) s.loft([[0.025, 0.031, 0.018, C.seam, -0.088], [0.045, 0.032, 0.024, C.jersey, -0.089], [0.13, 0.031, 0.022, C.seam, -0.094], [0.147, 0.031, 0.016, C.seam, -0.096]], 4, { square: 3, at: ([a, y, z]) => bent([a + x, y, z]) });
    },
    neck: s => s.loft([[-0.01, 0.06, 0.062, C.neck], [0.15, 0.051, 0.055, C.skin]], 10, { open: true }),
    // The head looks along y.
    head: s => {
        s.ball([0.073, 0.092, 0.1], C.skin, [0, 0.01, -0.01], 10, 6).ball([0.076, 0.07, 0.072], C.hair, [0, -0.035, -0.005], 10, 4);
        s.loft([[-0.004, 0.091, 0.128, C.helmet, -0.008], [0.03, 0.09, 0.131, C.helmet, -0.008], [0.062, 0.077, 0.116, C.helmet, -0.006], [0.087, 0.05, 0.085, C.helmet, -0.002]], 14, { at: ([x, y, z]) => [x, y, z + 0.018 + Math.max(0, -y) * -0.12] });
        for (const x of [-0.052, -0.026, 0, 0.026, 0.052]) s.loft([[-0.055, 0.0068, 0.012, C.vent], [0, 0.0085, 0.016, C.vent], [0.045, 0.0068, 0.012, C.vent]], 4, { open: true,
            at: ([w, y, z]) => {
                const a = 0.5 + (z + 0.055) / 0.1 * 1.05, k = Math.sqrt(1 - (x / 0.094) ** 2);
                return [x * (0.82 + 0.18 * Math.sin(a * 1.1)) + w, -0.008 - Math.cos(a) * 0.133 * k - y * 0.3, 0.027 + Math.sin(a) * 0.09 * k + y * 0.35];
            },
        });
    },
    thigh: s => s.loft([[0, 0.083, 0.094, C.bib], [0.08, 0.082, 0.092, C.bib], [0.18, 0.073, 0.08, C.bib, 0.002], [0.27, 0.062, 0.067, C.bib, 0.002], [0.29, 0.0625, 0.067, C.dark, 0.002], [0.294, 0.056, 0.06, C.skin, 0.002], [0.36, 0.051, 0.054, C.skin, 0.002], [THIGH, 0.048, 0.053, C.skin, 0.003]], 8),
    shank: s => s.loft([
        [0, 0.047, 0.051, C.skin, 0.003], [0.05, 0.047, 0.05, C.skin, -0.004], [0.11, 0.054, 0.058, C.skin, -0.014], [0.17, 0.05, 0.053, C.skin, -0.013], [0.235, 0.039, 0.041, C.skin, -0.007], [0.262, 0.037, 0.039, C.sock, -0.005],
        [0.35, 0.032, 0.035, C.sock, -0.001], [SHANK, 0.034, 0.038, C.sock],
    ], 8),
    // The shoe lies along z from the heel to the toe, its y axis up.
    shoe: s => s.loft([[-0.05, 0.03, 0.03, C.shoe, 0.002], [0, 0.034, 0.038, C.shoe, 0.008], [0.08, 0.037, 0.032, C.shoe], [0.15, 0.043, 0.024, C.shoe, -0.008], [0.19, 0.034, 0.018, C.shoe, -0.01]], 6, { square: 2.3 })
        .loft([[-0.055, 0.029, 0.007, C.sole, -0.032], [0.08, 0.034, 0.007, C.sole, -0.034], [0.15, 0.042, 0.007, C.sole, -0.034], [0.19, 0.032, 0.007, C.sole, -0.03]], 4, { square: 2.5, open: true }),
    upper: s => s.ball([0.057, 0.06, 0.05], C.jersey, [0, 0, 0.008], 8, 3).loft([[0, 0.056, 0.059, C.jersey], [0.08, 0.051, 0.055, C.jersey], [0.172, 0.049, 0.052, C.seam], [0.176, 0.041, 0.043, C.skin], [0.235, 0.038, 0.04, C.skin], [UPPER, 0.036, 0.037, C.skin]], 8),
    fore: s => s.loft([[0, 0.036, 0.037, C.skin], [0.06, 0.041, 0.04, C.skin], [0.13, 0.036, 0.034, C.skin], [0.2, 0.027, 0.025, C.skin], [0.215, 0.03, 0.028, C.dark], [0.25, 0.03, 0.026, C.dark]], 8).ball([0.034, 0.03, 0.05], C.dark, [0, 0, 0.275], 7, 4),
};

function wheel(s: Skin): void {
    const ring = (r: number, x: number, count: number) => Array.from({ length: count }, (_, i): Vec => [x, Math.cos(i / count * 2 * Math.PI) * r, Math.sin(i / count * 2 * Math.PI) * r]);
    s.bar(ring(WHEEL - 0.021, 0, 24), 0.021, C.tyre, 4, true);
    for (const x of [-1, 1]) s.plate([[0.302, 0.012, C.dark], [0.27, 0.01, C.dark]], [[0, x, 0], [0, 0, 1], [x, 0, 0], [0, 0, 0]], 24);
    ring(0.28, 0, 8).forEach(([, y, z], i) => s.bar([[i % 2 ? 0.026 : -0.026, y * 0.07, z * 0.07], [0, y, z]], 0.0016, C.metal, 3));
    s.bar([[-0.045, 0, 0], [0.045, 0, 0]], 0.019, C.dark, 7);
}

export function riderSkin(): Skin {
    const s = new Skin();
    PIECES.forEach((piece, k) => {
        s.tag = k;
        SHAPES[piece](s);
    });
    return s;
}

const spin = (angle: number, at: Vec): Axes => [[1, 0, 0], [0, Math.cos(angle), Math.sin(angle)], [0, -Math.sin(angle), Math.cos(angle)], at];
const within = (f: Axes, g: Axes): Axes => [turned(f, g[0]), turned(f, g[1]), turned(f, g[2]), placed(f, g[3])];
const mix = (a: readonly number[], b: readonly number[], t: number) => a.map((v, i) => v + (b[i] - v) * t) as Vec;
/** The middle joint between `a` and `b` for bones of two lengths, bent toward `way`. */
function joint(a: Vec, b: Vec, first: number, second: number, way: Vec): Vec {
    const d = sub(b, a), long = Math.min(Math.hypot(...d), (first + second) * 0.999), z = unit(d), h = (first * first - second * second + long * long) / (2 * long);
    const side = unit(along(way, z, -(way[0] * z[0] + way[1] * z[1] + way[2] * z[2])));
    return along(along(a, z, h), side, Math.sqrt(Math.max(0, first * first - h * h)));
}

/** A rod that casts the rider's shadow, and its radius. */
export type Rod = readonly [from: Vec, to: Vec, radius: number];
export interface Figure { frames: Axes[]; rods: Rod[]; lamp: Vec; /** How far the bike leans, as the tangent of the angle. */ lean: number }

/** The frame of each piece for a pose, the angles of the crank and the wheels, the turn of the head and the share of a foot on the ground. */
export function figure(pose: Pose, crank: number, wheels: number, look: number, foot: number): Figure {
    const wave = Math.sin(crank) * (1 - foot), sway = pose.rock, lean = wave * 0.045 * sway + foot * 0.07, c = Math.cos(lean), s = Math.sin(lean);
    const bike: Axes = [[c, 0, -s], [0, 1, 0], [s, 0, c], [0, 0, 0]], bob = Math.cos(2 * crank) * 0.004 * (1 + sway * 1.6) * (1 - foot), back = pose.back * Math.PI / 180;
    // A rider who stands has come off the saddle, with a leg on each side of the frame.
    const hip = along(mix(pose.hip, [0.025, 0.09, 0.92], foot), [-wave * 0.007 * (1 + sway) - lean * 0.9 * (1 - foot), 0, bob], 1);
    const tilt = wave * 0.05 * (0.5 + sway * 0.5), up = unit([-tilt * 0.35, Math.cos(back), Math.sin(back)]), belly: Vec = [0, Math.sin(back), -Math.cos(back)];
    const spine = bone(hip, along(hip, up, 1), belly), pelvis = bone(hip, along(hip, unit([0, Math.cos(back + BEND / 2), Math.sin(back + BEND / 2)]), 1), belly), drop = tilt * 0.9;
    // The hips drop on the side whose pedal is down.
    const hips = within(pelvis, [[Math.cos(drop), 0, Math.sin(drop)], [0, 1, 0], [-Math.sin(drop), 0, Math.cos(drop)], [0, 0, 0]]);
    const neck = placed(spine, bent([0, 0.01, 0.48])), top = along(along(neck, up, 0.05), [0, 0.06, 0.07], 1), face = unit([0, 1, pose.chin - 0.06]), crown: Vec = [0, -face[2], face[1]], ct = Math.cos(look), st = Math.sin(look);
    const frames: Record<Piece, Axes[]> = {
        bike: [[[1, 0, 0], [0, 1, 0], [0, 0, 1], [0, 0, 0]]], back: [spin(-wheels, REAR)], front: [spin(-wheels, FRONT)], crank: [spin(-crank, BOTTOM)], pedal: [], hips: [hips], trunk: [spine], neck: [bone(neck, top, [0, 1, 0])],
        head: [within([[1, 0, 0], cross(crown, [1, 0, 0]), crown, along(top, [0, 0.02, 0.055], 1)], [[ct, st, 0], [-st, ct, 0], [0, 0, 1], [0, 0, 0]])], thigh: [], shank: [], shoe: [], upper: [], fore: [],
    };
    const rods: Rod[] = [[placed(spine, [0, -0.01, 0.02]), placed(spine, [0, -0.01, 0.36]), 0.15], [placed(frames.head[0], [0, 0, 0.02]), placed(frames.head[0], [0, -0.02, 0.04]), 0.11], [[0, 0, 0.3], [0, 0.4, 0.72], 0.025], [[0, -0.15, 0.78], [0, 0.4, 0.84], 0.022]];
    for (const x of [-1, 1]) {
        // The heel drops on the way down and comes up behind: the toes point down most where the pedal is at the back, at a phase of a quarter turn.
        const phase = x > 0 ? crank : crank + Math.PI, down = x > 0 ? foot : 0, tread = 0.27 + 0.2 * Math.cos(phase - 1.85), point = tread * (1 - down), toe = unit([x * 0.05, Math.cos(point), -Math.sin(point)]), sole: Vec = [0, Math.sin(point), Math.cos(point)];
        const pedal: Vec = [x * TREAD, -Math.sin(phase) * CRANK, BOTTOM[2] - Math.cos(phase) * CRANK], ankle = mix(along(along(pedal, toe, -BALL), sole, UNDER), [0.24, 0.03, 0.1], down);
        const from = placed(hips, [x * 0.082, 0.01, -0.03]), knee = joint(from, ankle, THIGH, SHANK, [x * 0.06, 1, 0.5]), heel = along(ankle, sole, -0.045);
        frames.pedal.push(spin(-tread, pedal));
        frames.thigh.push(bone(from, knee, [0, 0.4, 1]));
        frames.shank.push(bone(knee, ankle, [0, 1, 0.3]));
        frames.shoe.push(bone(heel, along(heel, toe, 1), sole));
        const shoulder = placed(spine, bent([x * 0.157, 0.012, 0.398])), hand: Vec = [x * pose.hand[0], pose.hand[1] - 0.02, pose.hand[2] + 0.018], wrist = along(hand, unit(sub(hand, shoulder)), -0.02), elbow = joint(shoulder, wrist, UPPER, FORE, [x * pose.out, -0.35, -0.55]);
        frames.upper.push(bone(shoulder, elbow, [0, -1, 0]));
        frames.fore.push(bone(elbow, wrist, [0, -1, 0.2]));
        rods.push([from, knee, 0.07], [knee, ankle, 0.045], [shoulder, elbow, 0.045], [elbow, wrist, 0.035]);
    }
    const taken: Partial<Record<Piece, number>> = {};
    return {
        frames: PIECES.map(piece => within(bike, frames[piece][taken[piece] = (taken[piece] ?? -1) + 1])), rods: rods.map(([a, b, r]) => [placed(bike, a), placed(bike, b), r]), lamp: placed(bike, LAMP), lean: s / c,
    };
}
