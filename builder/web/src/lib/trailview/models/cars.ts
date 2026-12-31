// The cars of a road, in the soft low-poly style: one shell lofted through stations from the nose to the tail, with
// the glass, the lights and the bumpers as faces of the shell, and wheels as parts in its arches. Tier 1 keeps the
// stations that carry the outline and leaves out the arches, the pillars and the fittings.
import { rgb } from '../structures/mesh';
import { cross, sub, type Vec } from './flat';
import type { Sculpt } from './sculpt';

/** x to the right, y forward, z up, in metres; the origin lies on the ground in the middle between the axles. */
export interface Car {
    name: string;
    /** Metres. `axle`: from the origin to each axle. */
    length: number; width: number; height: number; axle: number;
    /** The paints of the body as sRGB hex numbers (0xRRGGBB), each about as often. */
    paints: number[];
    /** How often it comes in the traffic, against the others. */
    share: number;
    build(s: Sculpt, paint: number): void;
}

const GLASS = rgb('#28323b'), TRIM = rgb('#3d4145'), TYRE = rgb('#232527'), RIM = rgb('#b3b7bb'), UNDER = rgb('#1b1d1f');
const HEAD = rgb('#fff4d6'), TAIL = rgb('#c22a20'), PLATE = rgb('#efebdd'), STRIPE = rgb('#5d7487');
const WHITE = 0xf1f1ec, SILVER = 0xb4b9be, GREY = 0x4b5056, BLACK = 0x222426, BLUE = 0x27426c, RED = 0x8c302b, CREAM = 0xebe2cb;

interface Spec extends Omit<Car, 'build'> {
    /** The radius of a wheel. */
    wheel: number;
    /** How far each point of the profile lies inside the half-width, and how much more for each metre above the belt. */
    insets: number[];
    lean: number;
    /**
     * The stations from the nose to the tail: [y, half-width, the height of each point of the profile from the sill up].
     * Point 1 is the widest and point 2 the belt; the last is the edge of the flat top.
     */
    rows: number[][];
    /** The colours of the band behind each station but the last, a letter for each face from the sill up, the last the top. */
    bands: string[];
    /** The strips of the nose and the tail from the sill up: the letter of their ends and of their middle, which reaches `split` to each side. */
    nose: string[];
    tail: string[];
    split: number;
    /** The middles of the pillars between the side windows. */
    pillars: number[];
    /** A mirror: its y and its size. */
    mirror: Vec;
    fittings?(s: Sculpt): void;
}

type Face = [Vec[], number];

/** A convex face that turns away from `inside` and keeps its first corner, from which it fans. */
function outward(corners: Vec[], inside: Vec): Vec[] {
    const n = cross(sub(corners[1], corners[0]), sub(corners[2], corners[0]));
    const out = corners.reduce((sum, p) => sum + n[0] * (p[0] - inside[0]) + n[1] * (p[1] - inside[1]) + n[2] * (p[2] - inside[2]), 0);
    return out < 0 ? [corners[0], ...corners.slice(1).reverse()] : corners;
}

function build(car: Spec, s: Sculpt, paint: number): void {
    const m = s.model, n = car.insets.length, half = car.width / 2 - 0.01, r = car.wheel, tyre = 0.62 * r, arch = 2 * r + 0.04, wide = r + 0.06, flat = 0.6 * r;
    const colours: Record<string, number> = { b: rgb('#' + paint.toString(16).padStart(6, '0')), g: GLASS, d: TRIM, h: HEAD, r: TAIL, s: STRIPE };
    // The lights go last: `glowing` lights every triangle from its first on.
    const lit: Face[] = [];
    const face = (corners: Vec[], letter: string, inside: Vec) => {
        const turned = outward(corners, inside);
        if (letter === 'h' || letter === 'r') lit.push([turned, colours[letter]]);
        else m.poly(turned, colours[letter] ?? UNDER);
    };

    /** The row at y between two stations, and the band it lies in. */
    const at = (y: number): [number[], number] => {
        const i = Math.max(0, car.rows.findIndex(row => row[0] <= y) - 1), a = car.rows[i], b = car.rows[i + 1], t = (a[0] - y) / (a[0] - b[0]);
        return [a.map((v, k) => v + (b[k] - v) * t), i];
    };
    // [row, band, whether a pillar starts here]
    const stations: [number[], number, boolean][] = car.rows.map((row, i) => [row, i, false]);
    s.fine(() => {
        for (const axle of [car.axle, -car.axle]) for (const d of [wide, flat, -flat, -wide]) stations.push([...at(axle + d), false]);
        for (const y of car.pillars) stations.push([...at(y + 0.045), true], [...at(y - 0.045), false]);
        stations.sort((a, b) => b[0][0] - a[0][0]);
        // The sill of every station over a wheel follows the arch, and the widest point stays above it as the arch's lip.
        for (const station of stations) {
            const [y, w, sill, lip, ...rest] = station[0], d = Math.abs(Math.abs(y) - car.axle);
            if (d < wide - 1e-9) station[0] = [y, w, Math.max(sill, d > flat ? sill + ((arch - sill) * (wide - d)) / (wide - flat) : arch), Math.max(lip, Math.min(arch, sill + ((arch - sill) * (wide - d)) / (wide - flat)) + 0.05), ...rest];
        }
    });

    /** The profile of a row, up the right side and down the left. */
    const ring = ([y, w, ...z]: number[]): Vec[] => {
        const side = z.map((h, k): Vec => [w - car.insets[k] - car.lean * Math.max(0, h - z[2]), y, h]);
        return [...side, ...side.map(([x, , h]): Vec => [-x, y, h]).reverse()];
    };
    const rings = stations.map(([row]) => ring(row)), last = rings.length - 1;
    const middle = (...of: Vec[][]): Vec => {
        const all = of.flat();
        return [0, all.reduce((sum, p) => sum + p[1], 0) / all.length, all.reduce((sum, p) => sum + p[2], 0) / all.length];
    };
    for (let i = 0; i < last; i++) {
        const a = rings[i], b = rings[i + 1], inside = middle(a, b), [, band, pillar] = stations[i];
        for (let k = 0; k < 2 * n - 1; k++) {
            const part = Math.min(k, 2 * n - 2 - k), letter = car.bands[band][part];
            face([a[k], a[k + 1], b[k + 1], b[k]], pillar && part < n - 1 && letter === 'g' ? 'b' : letter, inside);
        }
        // Nobody sees under a far car.
        s.fine(() => face([a[2 * n - 1], a[0], b[0], b[2 * n - 1]], 'u', inside));
    }

    /**
     * An end of the shell in strips. A strip whose ends differ from its middle is three faces; a strip beside one takes
     * the cuts as corners, so no edge of a face ends in the middle of another.
     */
    const cap = (end: Vec[], strips: string[], inside: Vec) => {
        const cut = (k: number, x: number): Vec => [x, end[k][1], end[k][2]], c = car.split;
        const split = (k: number) => !!strips[k] && strips[k][0] !== strips[k][1];
        strips.forEach(([ends, mid], k) => {
            const a = end[k], b = end[k + 1], a2 = end[2 * n - 1 - k], b2 = end[2 * n - 2 - k], below = split(k - 1), above = split(k + 1);
            if (split(k) || (below && above)) {
                face([a, b, cut(k + 1, c), cut(k, c)], ends, inside);
                face([cut(k, c), cut(k + 1, c), cut(k + 1, -c), cut(k, -c)], mid, inside);
                face([cut(k, -c), cut(k + 1, -c), b2, a2], ends, inside);
            } else if (above) face([a, b, cut(k + 1, c), cut(k + 1, -c), b2, a2], mid, inside);
            else if (below) face([b, b2, a2, cut(k, -c), cut(k, c), a], mid, inside);
            else face([a, b, b2, a2], mid, inside);
        });
    };
    cap(rings[0], car.nose, middle(rings[1]));
    cap(rings[last], car.tail, middle(rings[last - 1]));

    for (const y of [car.axle, -car.axle]) for (const side of [-1, 1]) {
        // A wheel stands on a flat of its tyre. A far wheel lies on the shell, which has no arch, and shows the faces below the sill only.
        const sides = s.tier ? 6 : 10, reach = s.tier ? 1.05 * r : r / Math.cos(Math.PI / sides), z = reach * Math.cos(Math.PI / sides);
        const outer = s.tier ? half + 0.012 : half - 0.05;
        const disc = (x: number, radius: number, of = sides) => Array.from({ length: of }, (_, k): Vec => {
            const t = (2 * Math.PI * (k + 0.5)) / of - Math.PI / 2;
            return [side * x, y + radius * Math.cos(t), z + radius * Math.sin(t)];
        });
        const drum = (x0: number, x1: number, radius: number, colour: number, of = sides, faces = Array.from({ length: of }, (_, k) => k)) => {
            const a = disc(x0, radius, of), b = disc(x1, radius, of), inside: Vec = [side * (x0 + x1) / 2, y, z];
            for (const k of faces) m.poly(outward([a[k], a[(k + 1) % of], b[(k + 1) % of], b[k]], inside), colour);
            m.poly(outward(b, inside), colour);
            if (!s.tier) m.poly(outward(a, inside), colour);
        };
        drum(outer - tyre, outer, reach, TYRE, sides, s.tier ? [4, 5, 0] : undefined);
        s.fine(() => {
            drum(outer - 0.02, outer + 0.014, 0.6 * r, RIM, 8);
            // The dark of the arch behind the wheel: without it the ground shows through the gap about the tyre.
            const x = side * (outer - tyre - 0.03), low = (d: number) => at(y + d)[0][2];
            m.poly(outward([[x, y + wide, low(wide)], [x, y + flat, arch], [x, y - flat, arch], [x, y - wide, low(-wide)]], [0, y, r]), UNDER);
        });
    }

    s.fine(() => {
        // A blank plate on each bumper, and the mirrors on the doors.
        for (const row of [car.rows[0], car.rows[car.rows.length - 1]]) s.box([0, row[0], (row[2] + row[3]) / 2], [0.5, 0.06, 0.11], PLATE);
        const [y, deep, high] = car.mirror, belt = at(y)[0][4];
        for (const side of [-1, 1]) s.box([side * (half - 0.045), y, belt + high / 2 + 0.02], [0.14, deep, high], TRIM);
        car.fittings?.(s);
    });

    const first = m.triangles;
    for (const [corners, colour] of lit) m.poly(corners, colour);
    m.glowing(first);
}

const CAR = { insets: [0.04, 0, 0.02, 0.07, 0.2], lean: 0.22, nose: ['dd', 'hb', 'bb', 'bb'], tail: ['dd', 'rb', 'bb', 'bb'] };
const VAN = { insets: [0.04, 0, 0.01, 0.05, 0.11, 0.24], lean: 0.05, nose: ['dd', 'hd', 'bb', 'bb', 'bb'] };

const SPECS: Spec[] = [
    {
        ...CAR, name: 'Hatchback', share: 5, length: 4, width: 1.75, height: 1.5, axle: 1.275, wheel: 0.31, split: 0.45,
        paints: [WHITE, SILVER, GREY, BLACK, BLUE, RED],
        rows: [
            [2, 0.76, 0.32, 0.54, 0.76, 0.8, 0.82], [1.84, 0.855, 0.22, 0.56, 0.82, 0.87, 0.89], [0.95, 0.865, 0.2, 0.62, 0.97, 1.02, 1.04],
            [0.3, 0.865, 0.2, 0.63, 0.98, 1.38, 1.47], [-0.55, 0.865, 0.2, 0.63, 0.99, 1.41, 1.5], [-1.2, 0.865, 0.2, 0.63, 1, 1.39, 1.48],
            [-1.6, 0.86, 0.2, 0.63, 1, 1.35, 1.44], [-1.92, 0.84, 0.24, 0.62, 1, 1.04, 1.06], [-2, 0.77, 0.34, 0.6, 0.94, 0.97, 0.98],
        ],
        bands: ['dhbbb', 'bbbbb', 'bbgbg', 'bbgbb', 'bbgbb', 'bbbbb', 'bbbbg', 'drbbb'],
        pillars: [-0.45], mirror: [0.6, 0.07, 0.12],
    },
    {
        ...CAR, name: 'Estate car', share: 4, length: 4.7, width: 1.85, height: 1.48, axle: 1.4, wheel: 0.33, split: 0.5,
        paints: [SILVER, GREY, BLACK, WHITE, BLUE, RED],
        rows: [
            [2.35, 0.8, 0.3, 0.52, 0.72, 0.76, 0.78], [2.17, 0.905, 0.21, 0.55, 0.78, 0.83, 0.85], [1.08, 0.915, 0.19, 0.61, 0.93, 0.98, 1],
            [0.35, 0.915, 0.19, 0.62, 0.95, 1.35, 1.44], [-0.6, 0.915, 0.19, 0.62, 0.96, 1.37, 1.46], [-1.7, 0.91, 0.19, 0.62, 0.97, 1.36, 1.45],
            [-2.02, 0.9, 0.2, 0.62, 0.97, 1.33, 1.42], [-2.28, 0.87, 0.24, 0.6, 0.97, 1.01, 1.03], [-2.35, 0.8, 0.34, 0.58, 0.9, 0.93, 0.94],
        ],
        bands: ['dhbbb', 'bbbbb', 'bbgbg', 'bbgbb', 'bbgbb', 'bbbbb', 'bbbbg', 'drbbb'],
        pillars: [-0.3, -1.1], mirror: [0.68, 0.07, 0.12],
        // The roof rails.
        fittings: s => [-0.56, 0.56].forEach(x => s.box([x, -0.75, 1.465], [0.05, 2.1, 0.05], TRIM)),
    },
    {
        ...VAN, name: 'Delivery van', share: 2, length: 5.9, width: 2, height: 2.5, axle: 1.9, wheel: 0.35, split: 0.6,
        paints: [WHITE, WHITE, WHITE, SILVER, GREY],
        rows: [
            [2.85, 0.86, 0.36, 0.62, 0.95, 0.97, 1, 1.02], [2.68, 0.97, 0.26, 0.64, 1.02, 1.05, 1.08, 1.1], [2.2, 0.99, 0.24, 0.68, 1.22, 1.25, 1.28, 1.3],
            [1.6, 0.99, 0.24, 0.7, 1.25, 1.88, 1.96, 2], [1.15, 0.99, 0.24, 0.7, 1.25, 1.95, 2.36, 2.46], [0.75, 0.99, 0.24, 0.7, 1.25, 1.95, 2.4, 2.5],
            [-2.95, 0.98, 0.24, 0.7, 1.25, 1.95, 2.38, 2.48], [-3.05, 0.93, 0.36, 0.66, 1.25, 1.95, 2.34, 2.42],
        ],
        bands: ['dhbbbb', 'bbbbbb', 'bbgbbg', 'bbgbbb', 'bbgbbb', 'bbbbbb', 'drbbbb'],
        tail: ['dd', 'rb', 'bb', 'bb', 'bb'],
        pillars: [], mirror: [1.75, 0.08, 0.24],
    },
    {
        ...VAN, name: 'Camper van', share: 1.5, length: 6, width: 2.1, height: 2.8, axle: 1.8, wheel: 0.35, split: 0.7,
        paints: [WHITE, CREAM],
        rows: [
            [2.75, 0.87, 0.36, 0.74, 0.95, 0.97, 1, 1.02], [2.58, 0.98, 0.26, 0.8, 1.02, 1.05, 1.08, 1.1], [2.1, 1, 0.24, 0.98, 1.22, 1.25, 1.28, 1.3],
            [1.5, 1, 0.24, 1.05, 1.25, 1.88, 1.96, 2], [0.85, 1.04, 0.26, 1.05, 1.25, 1.9, 2.64, 2.76], [0.2, 1.04, 0.28, 1.05, 1.25, 1.9, 2.64, 2.76],
            [-1.3, 1.04, 0.28, 1.05, 1.25, 1.9, 2.64, 2.76], [-3.25, 1.04, 0.3, 1.05, 1.25, 1.9, 2.64, 2.76],
        ],
        bands: ['dhbbbb', 'bsbbbb', 'bsgbbg', 'bsgbbb', 'bsbbbb', 'bsgbbb', 'bsbbbb'],
        tail: ['bb', 'rs', 'bb', 'bb', 'bb'],
        pillars: [], mirror: [1.65, 0.08, 0.24],
        // A roof light, a rear window and a rear bumper under the plate.
        fittings: s => s.box([0, -1.6, 2.78], [0.6, 0.6, 0.08], TRIM).box([0, -3.25, 1.6], [1, 0.03, 0.5], GLASS).box([0, -3.25, 0.675], [1.96, 0.02, 0.2], TRIM),
    },
];

export const CARS: Car[] = SPECS.map(spec => ({ ...spec, build: (s, paint) => build(spec, s, paint) }));
