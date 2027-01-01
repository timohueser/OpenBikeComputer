// The cars of a road: four friendly ones with round corners, low windows, a light roof and large wheels, in one warm
// palette. Tier 1 keeps the outline and the colours and leaves out the fittings.
import { PAINT, Skin, type Axes } from './skin';
import type { Vec } from './flat';

/** x to the right, y forward, z up, in metres; the origin lies on the ground in the middle between the axles. */
export interface Car {
    name: string;
    /** Metres. `axle`: from the origin to each axle. `cab`: the front edge of the roof. */
    length: number; width: number; height: number; axle: number; cab: number;
    /** The paints of the body, each about as often. */
    paints: string[];
    /** How often it comes in the traffic, against the others. */
    share: number;
    build(tier: number): Skin;
}

const COLOURS = { cream: '#ece2c6', mustard: '#d9a53b', brick: '#b5533c', sage: '#8ba283', blue: '#6c93a8', teal: '#2f6468', rose: '#cf8f7d', ink: '#34404a' };
const DARK = '#2d3133', GLASS = '#3d5058', CHROME = '#c9c6ba', TYRE = '#2b2b2a', CREAM = COLOURS.cream, SILL = 0.24;

interface Spec {
    name: string; paints: (keyof typeof COLOURS)[]; share: number;
    /** The half-width, the back and the front, the top of the doors, the roof, and how far the roof comes down over the glass. */
    w: number; back: number; front: number; belt: number; top: number; lid: number;
    /** The back and the front of the glass at its foot and at the roof. */
    glass: [number, number]; roof: [number, number];
    axle: number; wheel: number; round: number;
    /** How far the bonnet and the boot fall. */
    drop: number; tail: number;
    pillars: number[];
    own?: boolean; box?: boolean; band?: boolean; bike?: boolean; load?: boolean;
}
const SPECS: Spec[] = [
    { name: 'Little one', paints: ['brick', 'mustard', 'teal', 'blue'], share: 4, w: 0.8, back: -1.68, front: 1.68, belt: 0.93, top: 1.43, lid: 0.13, glass: [-1.34, 0.78], roof: [-0.98, 0.06], axle: 1.1, wheel: 0.3, round: 0.42, drop: 0.19, tail: 0.13, pillars: [-0.34] },
    { name: 'Estate', paints: ['blue', 'sage', 'ink', 'brick'], share: 4, own: true, w: 0.89, back: -2.25, front: 2.25, belt: 0.95, top: 1.44, lid: 0.13, glass: [-2.1, 1], roof: [-1.84, 0.24], axle: 1.38, wheel: 0.33, round: 0.24, drop: 0.14, tail: 0, pillars: [-0.25, -1.2], bike: true },
    { name: 'Parcel van', paints: ['mustard', 'blue', 'brick'], share: 2, w: 0.98, back: -2.6, front: 2.5, belt: 1.27, top: 2.16, lid: 0.34, glass: [0.45, 2.22], roof: [-2.45, 1.6], axle: 1.65, wheel: 0.35, round: 0.34, drop: 0.16, tail: 0, pillars: [], box: true },
    { name: 'Camper', paints: ['sage', 'rose', 'teal'], share: 2, w: 0.95, back: -2.3, front: 2.3, belt: 1.19, top: 1.96, lid: 0.27, glass: [-2.14, 2.18], roof: [-1.98, 1.68], axle: 1.42, wheel: 0.35, round: 0.44, drop: 0.05, tail: 0, pillars: [1, 0.1, -0.95], band: true, load: true },
];

const smooth = (from: number, to: number, x: number) => (t => t * t * (3 - 2 * t))(Math.max(0, Math.min(1, (x - from) / (to - from))));

function build(c: Spec, tier: number): Skin {
    const s = new Skin(), fine = tier === 0, { w, back, front, belt, top, lid, round: r, axle } = c, edges = fine ? 5 : 2, roof = c.own ? PAINT : CREAM, tall = c.box || c.band;
    const bend = (x: number, y: number, z: number) => {
        const t = Math.max(0, (z - 0.45) / (belt - 0.45));
        return z - t * (c.drop * smooth(c.glass[1] - 0.3, front, y) + c.tail * smooth(c.glass[0] + 0.3, back, y) + 0.018 * (x / w) ** 2);
    };
    const mid = SILL + (belt - SILL) * 0.62, line = c.band ? CREAM : PAINT;
    s.stack([
        [SILL, w - 0.07, back + 0.1, front - 0.1, r * 0.8, DARK], [SILL + 0.1, w - 0.035, back + 0.04, front - 0.04, r * 0.9, DARK], [SILL + 0.105, w - 0.025, back + 0.03, front - 0.03, r, PAINT],
        [SILL + 0.24, w - 0.004, back + 0.004, front - 0.004, r, PAINT], [mid, w, back, front, r, line], ...c.band ? [[mid + 0.045, w, back, front, r, PAINT] as const] : [],
        [belt - 0.1, w - 0.012, back + 0.015, front - 0.02, r, PAINT], [belt - 0.035, w - 0.045, back + 0.05, front - 0.06, r * 0.95, PAINT], [belt, w - 0.11, back + 0.12, front - 0.14, r * 0.8, PAINT],
    ], edges, bend);
    // The roof comes down over the glass, so that the windows stay low.
    const g = w - 0.095, t = w - (c.box ? 0.12 : 0.17), [g0, g1] = c.glass, [r0, r1] = c.roof, gr = Math.min(r, 0.3), edge = top - lid, half = (belt + edge) / 2, y = (ends: [number, number]) => (ends[0] + ends[1]) / 2;
    if (c.box) s.stack([[belt - 0.05, w - 0.03, back + 0.02, 0.5, 0.16, PAINT], [edge - 0.05, w - 0.08, back + 0.07, 0.42, 0.18, PAINT], [edge + 0.02, w - 0.1, back + 0.1, 0.4, 0.18, PAINT]], edges);
    s.stack([[belt - 0.06, g, g0, g1, gr, GLASS], [half, (g + t) / 2 + 0.01, y([g0, r0]) - 0.012, y([g1, r1]) + 0.012, gr, GLASS], [edge, t, r0, r1, gr, GLASS]], edges);
    s.stack([
        [edge - 0.015, t + 0.024, r0 - 0.035, r1 + 0.045, gr, roof], [edge + 0.02, t + 0.034, r0 - 0.045, r1 + 0.055, gr + 0.02, roof], [top - 0.06, t + 0.012, r0 - 0.012, r1 - lid * 0.25, gr + 0.02, roof],
        [top - 0.02, t - 0.02, r0 + 0.025, r1 - lid * 0.25 - 0.05, gr, roof], [top, t - 0.12, r0 + 0.13, r1 - lid * 0.25 - 0.17, gr, roof],
    ], edges, (x, _, z) => z + 0.025 * (1 - (x / w) ** 2));
    for (const side of [-1, 1]) {
        const post = (from: number, to: number, x: number, radius: number) => s.bar([[side * (g - x), from, belt - 0.04], [side * (t - x), to, edge]], radius, PAINT, fine ? 5 : 3), corner = gr * 0.3;
        if (!c.box) post(g0 + corner, r0 + corner, corner, 0.035);
        post(g1 - corner, r1 - corner, corner, 0.034);
        if (fine) for (const q of c.pillars) post(q, q * 0.97, -0.005, 0.026);
        for (const a of [axle, -axle]) wheel(s, c, side, a, fine);
        // Round lamps with a light rim, and small rear ones.
        const lamp: Vec = [side * (w - Math.max(0.24, r * 0.62)), 0, tall ? 0.72 : 0.64], rear: Vec = [side * (w - Math.max(0.17, r * 0.5)), 0, tall ? 0.78 : 0.66];
        const inset = ([x]: Vec) => r * (1 - Math.sqrt(1 - Math.max(0, (Math.abs(x) - w + r) / r) ** 2)) + 0.01, ahead = ([x, , z]: Vec): Axes => [[-1, 0, 0], [0, 0, 1], [0, 1, 0], [x, front - inset([x, 0, 0]), z]];
        if (fine) s.plate([[0.13, -0.03, CHROME], [0.128, 0.02, CHROME], [0.1, 0.035, CHROME], [0.095, 0.03, CHROME]], ahead(lamp), 16);
        s.glow = true;
        s.plate([[fine ? 0.097 : 0.125, 0.025, '#fff3cf'], [0.06, 0.05, '#fffbe9'], [0, 0.055, '#fffbe9']], ahead(lamp), fine ? 16 : 6);
        s.net([-1, 1].map(k => [[-1, -1], [1, -1], [1, 1], [-1, 1]].map(([px, pz]): Vec => [rear[0] + px * (k < 0 ? 0.06 : 0.042), back + inset(rear) - (k < 0 ? -0.02 : 0.03), rear[2] + pz * (tall ? 0.125 : 0.08) * (k < 0 ? 1.08 : 1)])), ['#a8271c', '#a8271c']);
        s.face([[-1, -1], [1, -1], [1, 1], [-1, 1]].map(([px, pz]): Vec => [rear[0] + px * 0.042, back + inset(rear) - 0.03, rear[2] + pz * (tall ? 0.125 : 0.08)]), [0, -1, 0], '#d8402e');
        s.glow = false;
        if (!fine) continue;
        const mirror = g1 - 0.24;
        s.bar([[side * (g - 0.01), mirror, belt + 0.02], [side * (w + 0.06), mirror + 0.02, belt + 0.09]], 0.014, DARK, 4);
        s.ball([0.062, 0.035, tall ? 0.12 : 0.06], tall ? DARK : PAINT, [side * (w + 0.1), mirror + 0.02, belt + (tall ? 0.17 : 0.11)], 8, 4);
        for (const q of c.box ? [1] : c.band ? [0.95] : c.pillars.map(pillar => pillar + 0.15)) s.box([side > 0 ? w - 0.02 : -w - 0.018, q, belt - 0.16], [side > 0 ? w + 0.018 : 0.02 - w, q + 0.15, belt - 0.13], CHROME);
    }
    for (const [end, way] of [[front, 1], [back, -1]]) {
        const long = w - r * 0.75;
        if (fine) {
            s.loft([[-long, 0.045, 0.055, CHROME], [long, 0.045, 0.055, CHROME]], 8, { square: 3, at: ([x, z, along]) => [along, end + way * (0.012 + x), 0.4 + z] });
            s.box([-0.24, Math.min(end + way * 0.03, end + way * 0.075), 0.46], [0.24, Math.max(end + way * 0.03, end + way * 0.075), 0.56], '#f3eede');
        } else s.box([-long, Math.min(end, end + way * 0.05), 0.35], [long, Math.max(end, end + way * 0.05), 0.46], CHROME);
    }
    if (c.band) s.plate([[0.14, 0, CHROME], [0.13, 0.03, CREAM], [0, 0.035, CREAM]], [[-1, 0, 0], [0, 0, 1], [0, 1, 0], [0, front - 0.012, 0.93]], fine ? 18 : 8);
    if (c.bike) bicycle(s, top, fine);
    if (c.load) {
        const z = top + 0.07;
        if (fine) {
            for (const side of [-0.62, 0.62]) s.bar([[side, -1.9, z + 0.03], [side, 0.2, z + 0.03]], 0.018, DARK, 4);
            for (const q of [-1.9, -1.2, -0.5, 0.2]) s.bar([[-0.62, q, z + 0.03], [0.62, q, z + 0.03]], 0.018, DARK, 4);
        }
        s.stack([[z + 0.03, 0.3, -1.75, -0.95, 0.06, COLOURS.rose], [z + 0.3, 0.3, -1.75, -0.95, 0.06, COLOURS.rose], [z + 0.33, 0.27, -1.72, -0.98, 0.06, COLOURS.rose]], fine ? 3 : 1);
        s.loft([[-0.5, 0.11, 0.11, COLOURS.teal], [0.5, 0.11, 0.11, COLOURS.teal]], fine ? 12 : 6, { at: ([x, q, along]) => [along, x - 0.35, z + 0.17 + q] });
    }
    return s;
}

/** A wheel with a light cap in a dark arch, and a lip of paint over it. */
function wheel(s: Skin, { w, wheel: r }: Spec, side: number, at: number, fine: boolean): void {
    const sides = fine ? 18 : 8, count = fine ? 10 : 5, axes: Axes = [[0, side, 0], [0, 0, 1], [side, 0, 0], [side * w, at, r]];
    const arch = Array.from({ length: count + 1 }, (_, i): Vec => (a => [side * (w + 0.004), at + Math.cos(a) * (r + 0.075), r + Math.sin(a) * (r + 0.075)])((-0.07 + i / count * 1.14) * Math.PI));
    if (fine) s.bar(arch, 0.03, PAINT, 4);
    s.face(arch.map(([x, y, z]): Vec => [x + side * 0.004, y, z]), [side, 0, 0], DARK);
    s.plate([[r, -0.17, TYRE], [r, 0.03, TYRE], [r - 0.03, 0.05, TYRE], [r * 0.6, 0.053, TYRE]].slice(fine ? 0 : 1) as [number, number, string][], axes, sides);
    s.plate([[r * 0.66, 0.056, CREAM], [0, 0.072, CREAM]], axes, sides);
    if (fine) s.plate([[r * 0.27, 0.066, CHROME], [0, 0.088, CHROME]], axes, 10);
}

/** A bicycle on the roof. */
function bicycle(s: Skin, top: number, fine: boolean): void {
    const x = 0.22, z = top + 0.095, sides = fine ? 4 : 3, bar = (points: Vec[], radius: number, colour = COLOURS.mustard) => s.bar(points, radius, colour, sides);
    for (const at of [-1.12, -0.1]) s.bar(Array.from({ length: fine ? 16 : 8 }, (_, i): Vec => (a => [x, at + Math.cos(a) * 0.33, z + 0.33 + Math.sin(a) * 0.33])(i / (fine ? 8 : 4) * Math.PI)), 0.021, DARK, sides, true);
    bar([[x, -0.69, z + 0.27], [x, -0.84, z + 0.8]], 0.018);
    bar([[x, -0.83, z + 0.76], [x, -0.32, z + 0.82]], 0.018);
    bar([[x, -0.69, z + 0.27], [x, -0.28, z + 0.7]], 0.02);
    bar([[x, -0.32, z + 0.86], [x, -0.1, z + 0.33]], 0.016);
    if (!fine) return;
    bar([[x, -1.12, z + 0.33], [x, -0.69, z + 0.27]], 0.014);
    bar([[x, -1.12, z + 0.33], [x, -0.83, z + 0.76]], 0.011);
    bar([[x - 0.2, -0.3, z + 0.93], [x + 0.2, -0.3, z + 0.93]], 0.015, DARK);
    bar([[x, -0.95, z + 0.9], [x, -0.72, z + 0.9]], 0.03, DARK);
    for (const q of [0.05, -1.3]) {
        bar([[-0.64, q, z], [0.64, q, z]], 0.02, DARK);
        for (const side of [-0.6, 0.6]) bar([[side, q, top - 0.03], [side, q, z]], 0.02, DARK);
    }
}

export const CARS: Car[] = SPECS.map(spec => ({
    name: spec.name, length: spec.front - spec.back, width: 2 * spec.w, height: spec.top, axle: spec.axle, cab: (spec.roof[1] + spec.glass[1]) / 2, share: spec.share,
    paints: spec.paints.map(name => COLOURS[name]), build: tier => build(spec, tier),
}));
