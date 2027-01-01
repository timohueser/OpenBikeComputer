// The modelling kit of smooth models, which a rider sees from a few metres away: the cars of a ride and the rider ahead.
// A part is a net of rings whose corners share their normals, so a round shape takes few triangles and still shows no
// facets. A triangle takes the colour and the piece of its first corner, so an edge between two colours takes no corners
// of its own either.
import { linear } from '../ground/rules';
import { cross, sub, type Vec } from './flat';
import { along } from './sculpt';

export const unit = (a: Vec): Vec => along([0, 0, 0], a, 1 / (Math.hypot(...a) || 1));
export const dot = (a: Vec, b: Vec) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
/** The axes of a frame and its origin. */
export type Axes = readonly [x: Vec, y: Vec, z: Vec, at: Vec];
export const turned = ([x, y, z]: readonly [Vec, Vec, Vec, ...Vec[]], p: Vec): Vec => along(along(along([0, 0, 0], x, p[0]), y, p[1]), z, p[2]);
export const placed = (f: Axes, p: Vec): Vec => along(turned(f, p), f[3], 1);
/** The frame whose z axis goes from `a` to `b` and whose y axis points to `front`. */
export function bone(a: Vec, b: Vec, front: Vec): Axes {
    const z = unit(sub(b, a)), x = unit(cross(front, z));
    return [x, cross(z, x), z, a];
}

/** A rounded plan outline: its height, its half-width, its back and its front, and the radius of its corners. */
export type Plan = readonly [z: number, w: number, back: number, front: number, r: number, colour: string];
/** A ring of a loft: its place on the axis, its half-widths, its colour and how far its middle lies off the axis. */
export type Ring = readonly [z: number, x: number, y: number, colour: string, off?: number];
interface Loft { /** Above 2 a ring is boxier. */ square?: number; at?: (p: Vec) => Vec; /** Without its round ends. */ open?: boolean }

/** Bytes of a vertex: the place as three floats, the normal and the lamp as signed bytes, the colour and the tag as bytes. */
export const VERTEX_BYTES = 20;
/** In place of a colour: each car's own paint. */
export const PAINT = 'paint';

export class Skin {
    /** The lamps of the next parts glow; `tag` is the byte beside the colour: 0 takes the paint, and the rider's pieces have their numbers. */
    glow = false;
    tag = 255;
    private readonly places: number[] = [];
    private readonly normals: number[] = [];
    private readonly looks: { colour: string; glow: boolean; tag: number }[] = [];
    private readonly corners: number[] = [];

    get vertices(): number {
        return this.looks.length;
    }

    get triangles(): number {
        return this.corners.length / 3;
    }

    /** The corners of triangle `t`, as places. */
    triangle(t: number): Vec[] {
        return [0, 1, 2].map(k => this.places.slice(3 * this.corners[3 * t + k], 3 * this.corners[3 * t + k] + 3) as Vec);
    }

    normal(vertex: number): Vec {
        return this.normals.slice(3 * vertex, 3 * vertex + 3) as Vec;
    }

    /** The corners of triangle `t`, as numbers of vertices. */
    at(t: number): number[] {
        return this.corners.slice(3 * t, 3 * t + 3);
    }

    /** A net of closed rows, each in one colour up to the next one, which turns its face away from its middle. */
    net(rows: readonly Vec[][], colours: readonly string[], open = false): this {
        const first = this.vertices, last = rows.length - 1, n = rows[0].length, normals: Vec[] = [], middle = [0, 0, 0] as Vec, step = open ? 1 : n;
        for (const row of rows) for (const p of row) for (let k = 0; k < 3; k++) middle[k] += p[k] / (n * rows.length);
        let out = 0;
        rows.forEach((row, j) => row.forEach((p, i) => {
            const before = open ? Math.max(0, i - 1) : (i + n - 1) % n, after = open ? Math.min(n - 1, i + 1) : (i + 1) % n;
            const normal = unit(cross(sub(row[after], row[before]), sub(rows[Math.min(last, j + 1)][i], rows[Math.max(0, j - 1)][i])));
            out += dot(normal, sub(p, middle));
            normals.push(normal);
            this.places.push(...p);
            this.looks.push({ colour: colours[j], glow: this.glow, tag: colours[j] === PAINT ? 0 : this.tag });
        }));
        // A row that closes to a line or to a point has no edge to turn from there: it looks where the row beside it looks. A normal of no length draws black.
        rows.forEach((row, j) => {
            const beside = normals.slice((j ? j - 1 : 1) * n, (j || 2) * n), sum = [0, 1, 2].map(k => beside.reduce((all, normal) => all + normal[k], 0)) as Vec, point = Math.hypot(...sub(row[0], row[n >> 1])) < 1e-6;
            for (let i = 0; i < n; i++) if (Math.hypot(...normals[j * n + i]) < 0.5) normals[j * n + i] = point ? unit(sum) : beside[i];
        });
        const way = out < 0 ? -1 : 1;
        for (const normal of normals) this.normals.push(...normal.map(v => v * way));
        const triangle = (a: number, b: number, c: number) => this.corners.push(first + a, first + (way > 0 ? b : c), first + (way > 0 ? c : b));
        for (let j = 0; j < last; j++) for (let i = 0; i < n - (step === 1 ? 1 : 0); i++) {
            const k = (i + 1) % n, a = j * n + i, b = j * n + k, c = b + n, d = a + n;
            if (Math.hypot(...sub(rows[j][i], rows[j][k])) > 1e-6) triangle(a, b, c);
            if (Math.hypot(...sub(rows[j + 1][i], rows[j + 1][k])) > 1e-6) triangle(a, c, d);
        }
        return this;
    }

    /** A flat convex face that looks along `n`. */
    face(points: readonly Vec[], n: Vec, colour: string): this {
        const first = this.vertices, turns = dot(cross(sub(points[1], points[0]), sub(points[2], points[0])), n) < 0;
        for (const p of points) {
            this.places.push(...p);
            this.normals.push(...n);
            this.looks.push({ colour, glow: this.glow, tag: colour === PAINT ? 0 : this.tag });
        }
        for (let i = 1; i + 1 < points.length; i++) this.corners.push(first, first + (turns ? i + 1 : i), first + (turns ? i : i + 1));
        return this;
    }

    /** Rounded plan outlines on each other, with a flat top: a body with `n` edges at each corner. `bend` moves a height. */
    stack(rows: readonly Plan[], n: number, bend: (x: number, y: number, z: number) => number = (_, __, z) => z): this {
        const rings = rows.map(([z, w, back, front, r]) => [[w - r, front - r], [r - w, front - r], [r - w, back + r], [w - r, back + r]].flatMap(([x, y], quarter) => Array.from({ length: n + 1 }, (_, i): Vec => {
            const a = (quarter + i / n) * Math.PI / 2, px = x + Math.cos(a) * r, py = y + Math.sin(a) * r;
            return [px, py, bend(px, py, z)];
        })));
        this.net(rings, rows.map(row => row[5]));
        return this.face(rings.at(-1)!, [0, 0, 1], rows.at(-1)![5]);
    }

    /** A skin through rings along z. */
    loft(rings: readonly Ring[], sides: number, { square = 2, at = p => p, open = false }: Loft = {}): this {
        const first = rings[0], last = rings.at(-1)!, low = Math.min(first[1], first[2]) * 0.6, high = Math.min(last[1], last[2]) * 0.6;
        const ends = (ring: Ring, by: number): Ring[] => [[ring[0] + by * 0.6, ring[1] * 0.72, ring[2] * 0.72, ring[3], ring[4]], [ring[0] + by, 0, 0, ring[3], ring[4]]];
        const all = open ? rings : [...ends(first, -low).reverse(), ...rings, ...ends(last, high)], bent = (v: number) => Math.sign(v) * Math.abs(v) ** (2 / square);
        return this.net(all.map(([z, rx, ry, , off = 0]) => Array.from({ length: sides }, (_, i) => {
            const a = i / sides * 2 * Math.PI;
            return at([bent(Math.cos(a)) * rx, off + bent(Math.sin(a)) * ry, z]);
        })), all.map(ring => ring[3]));
    }

    ball([rx, ry, rz]: Vec, colour: string, at: Vec, sides: number, bands = 5): this {
        return this.net(Array.from({ length: bands + 1 }, (_, j) => Array.from({ length: sides }, (_, i): Vec => {
            const a = i / sides * 2 * Math.PI, b = (j / bands - 0.5) * Math.PI, c = Math.cos(b);
            return [at[0] + Math.cos(a) * rx * c, at[1] + Math.sin(a) * ry * c, at[2] + Math.sin(b) * rz];
        })), Array.from({ length: bands + 1 }, () => colour));
    }

    /** A bar through points, with no ends. */
    bar(points: readonly Vec[], radius: number | readonly number[], colour: string, sides: number, closed = false): this {
        const n = points.length, rows = points.map((p, i) => {
            const before = points[closed ? (i + n - 1) % n : Math.max(0, i - 1)], after = points[closed ? (i + 1) % n : Math.min(n - 1, i + 1)], r = typeof radius === 'number' ? radius : radius[i];
            const axes = bone([0, 0, 0], sub(after, before), [0.9, 0.3, 0.31]);
            return Array.from({ length: sides }, (_, k) => along(p, turned(axes, [Math.cos(k / sides * 2 * Math.PI), Math.sin(k / sides * 2 * Math.PI), 0]), r));
        });
        if (closed) rows.push(rows[0]);
        return this.pipe(rows, points, colour);
    }

    /** As `net`, for a bent bar: its faces turn away from the line in it. */
    private pipe(rows: readonly Vec[][], line: readonly Vec[], colour: string): this {
        const from = this.normals.length, corners = this.corners.length;
        this.net(rows, rows.map(() => colour));
        let out = 0;
        rows.forEach((row, j) => row.forEach((p, i) => { out += dot(this.normals.slice(from + 3 * (j * row.length + i), from + 3 * (j * row.length + i) + 3) as Vec, sub(p, line[j % line.length])); }));
        if (out >= 0) return this;
        for (let i = from; i < this.normals.length; i++) this.normals[i] *= -1;
        for (let i = corners; i < this.corners.length; i += 3) [this.corners[i + 1], this.corners[i + 2]] = [this.corners[i + 2], this.corners[i + 1]];
        return this;
    }

    /** A round plate on `axes`, which looks along z: rings of [radius, height]. */
    plate(rings: readonly (readonly [r: number, z: number, colour: string])[], axes: Axes, sides: number): this {
        return this.net(rings.map(([r, z]) => Array.from({ length: sides }, (_, i) => placed(axes, [Math.cos(i / sides * 2 * Math.PI) * r, Math.sin(i / sides * 2 * Math.PI) * r, z]))), rings.map(ring => ring[2])).facing(axes[2], sides * rings.length);
    }

    /** Turns the last `count` vertices so that they look along `n`. */
    private facing(n: Vec, count: number): this {
        const from = this.normals.length - 3 * count;
        let sum = 0;
        for (let i = from; i < this.normals.length; i += 3) sum += dot(this.normals.slice(i, i + 3) as Vec, n);
        if (sum >= 0) return this;
        for (let i = from; i < this.normals.length; i++) this.normals[i] *= -1;
        const first = from / 3;
        for (let i = this.corners.length - 3; i >= 0 && this.corners[i] >= first; i -= 3) [this.corners[i + 1], this.corners[i + 2]] = [this.corners[i + 2], this.corners[i + 1]];
        return this;
    }

    box([x0, y0, z0]: Vec, [x1, y1, z1]: Vec, colour: string): this {
        const p = (k: number): Vec => [k & 1 ? x1 : x0, k & 2 ? y1 : y0, k & 4 ? z1 : z0];
        return this.face([0, 1, 5, 4].map(p), [0, -1, 0], colour).face([2, 3, 7, 6].map(p), [0, 1, 0], colour).face([0, 2, 6, 4].map(p), [-1, 0, 0], colour)
            .face([1, 3, 7, 5].map(p), [1, 0, 0], colour).face([4, 5, 7, 6].map(p), [0, 0, 1], colour);
    }

    /** Writes the vertices at vertex `base` of a buffer, and the corners to `index`. */
    write(vertices: ArrayBuffer, base: number, index: number[]): void {
        const floats = new Float32Array(vertices), signed = new Int8Array(vertices), bytes = new Uint8Array(vertices), light = new Map<string, number[]>();
        this.looks.forEach(({ colour, glow, tag }, v) => {
            const at = (base + v) * VERTEX_BYTES;
            let roots = light.get(colour);
            // The square root of linear light keeps the steps of a dark colour in a byte.
            if (!roots) light.set(colour, roots = colour === PAINT ? [0, 0, 0] : linear(colour).map(c => Math.round(255 * Math.sqrt(c))));
            for (let k = 0; k < 3; k++) {
                floats[at / 4 + k] = this.places[3 * v + k];
                signed[at + 12 + k] = Math.round(127 * this.normals[3 * v + k]);
                bytes[at + 16 + k] = roots[k];
            }
            signed[at + 15] = glow ? 127 : 0;
            bytes[at + 19] = tag;
        });
        for (const corner of this.corners) index.push(corner);
    }
}
