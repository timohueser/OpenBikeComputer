// The stations along a line: points on its curve, a fresh sampling of the Hermite spans that the stamp
// cuts into chords, each with its height and its frame across the road.
import { crossSlope, metresPerUnit, mitre, type Line } from '../terrain/bins';
import { pointOn, spanOf } from '../stream/curve';

/** The longest step between two stations: the band anchors to the ground at each. */
export const STEP_M = 2;
/**
 * The most that the curve turns between two stations, so offset edges stay smooth; but stations lie
 * MIN_STEP_M apart at least: a vertex rounds to a share of a world unit, which tilts the face of a short
 * step, and a flat-shaded kerb then flickers from light to shade.
 */
const MAX_TURN = 2 * Math.PI / 180, MIN_STEP_M = 1;
/** Curve samples are this far apart. */
const FINE_M = 0.25;

/** A band may reach this share of the way to a tight bend's middle: past it, its faces fold into spikes. */
const FOLD = 0.9;


export interface Station {
    x: number;
    y: number;
    z: number;
    /** Across to the left, world units per metre. */
    ax: number;
    ay: number;
    /** Metres from the line's start. */
    along: number;
    /** The segment that the station lies on, for the per-segment data. */
    v: number;
    /** The rise per metre to the left: a bend's banking or a junction's plane, as the stamp holds it. */
    bank: number;
    /** The carriageway's half-width here. */
    h: number;
    /** A track's count of sleepers from its start. */
    sleepers?: number;
    /** Near a sidewalk's end, the share that its kerb and slab lie lowered to the road, on its left and its right. */
    end?: [number, number];
}

/** The metres along its stroke of a point `along` metres from a line's start, or those metres where it has no stroke. */
export const strokeMetres = ({ stroke }: Line, along: number) => (stroke ? stroke.at + stroke.sign * along : along);

const angle = (a: number) => Math.atan2(Math.sin(a), Math.cos(a));

/**
 * The stations of a line, in order; `half` gives the half-width at a vertex. Each span between two vertices
 * of the tile is sampled alone, from a station on its first vertex, so two tiles that hold a span agree.
 */
export function stationsOf(line: Line, half: (v: number) => number): Station[] {
    const n = line.z.length, out: Station[] = [], tangent = (v: number) => { const [x, y] = mitre(line, v); return Math.atan2(y, x); };
    let along = 0, run = 0, kept = tangent(0), before = kept;
    const place = (v: number, u: number, metres: number, x: number, y: number, z: number, t: number) => {
        const m = metresPerUnit(y), [h0, h1] = [half(v), half(v + 1)], sleepers = line.sleepers;
        out.push({
            x, y, z, ax: Math.sin(t) / m, ay: -Math.cos(t) / m, along, v, bank: -crossSlope(line, v, u * metres, (1 - u) * metres), h: h0 + (h1 - h0) * u,
            sleepers: sleepers && sleepers[v] + (sleepers[v + 1] - sleepers[v]) * u,
        });
    };
    for (let v = 0; v + 1 < n; v++) {
        const [ax, ay, bx, by] = [line.xy[2 * v], line.xy[2 * v + 1], line.xy[2 * v + 2], line.xy[2 * v + 3]], [z0, z1] = [line.z[v], line.z[v + 1]];
        const dx = bx - ax, dy = by - ay, metres = Math.hypot(dx, dy) * metresPerUnit((ay + by) / 2), rise = (z1 - z0) / (metres || 1);
        const [t0, t1] = [tangent(v), tangent(v + 1)], chord = Math.atan2(dy, dx), straight = Math.abs(angle(t0 - chord)) + Math.abs(angle(t1 - chord)) < 1e-3;
        const span = spanOf(dx, dy, t0, t1, z0, z1, line.plan?.grade[v] ?? rise, line.plan?.grade[v + 1] ?? rise, metres);
        const fine = straight ? Math.max(1, Math.ceil(metres / STEP_M)) : Math.max(8, Math.ceil(metres / FINE_M)), last = metres / fine;
        if (v === 0) place(0, 0, metres, ax, ay, z0, t0);
        for (let k = 1, x = ax, y = ay; k <= fine; k++) {
            const u = k / fine, c = k < fine ? pointOn(span, u) : undefined, nx = c ? ax + c.x : bx, ny = c ? ay + c.y : by, t = c?.tangent ?? t1, d = c ? Math.hypot(nx - x, ny - y) * metresPerUnit(ny) : last;
            along += d;
            run += d;
            [x, y] = [nx, ny];
            // A line ends on a station, as does each vertex of the tile, and each side of a change of its sidewalks has one.
            const forced = k === fine && (v + 2 === n || (line.anchors?.[v + 1] ?? true) || line.sidewalks?.[v] !== line.sidewalks?.[v + 1]);
            if (!forced && run + d <= STEP_M && (run + d <= MIN_STEP_M || Math.abs(angle(t - kept)) + Math.abs(angle(t - before)) <= MAX_TURN)) {
                before = t;
                continue;
            }
            run = 0;
            kept = before = t;
            place(v, u, metres, nx, ny, c?.z ?? z1, t);
        }
    }
    return out;
}

/** A station a share u of the way from s to t. */
export function between(s: Station, t: Station, u: number): Station {
    const mix = (a: number, b: number) => a + (b - a) * u;
    return {
        x: mix(s.x, t.x), y: mix(s.y, t.y), z: mix(s.z, t.z), ax: mix(s.ax, t.ax), ay: mix(s.ay, t.ay), along: mix(s.along, t.along), v: u < 1 ? s.v : t.v, bank: mix(s.bank, t.bank), h: mix(s.h, t.h),
        sleepers: s.sleepers === undefined || t.sleepers === undefined ? undefined : mix(s.sleepers, t.sleepers),
    };
}

/** The station `metres` along stations of a line, at most at its ends. */
export function stationAt(stations: Station[], metres: number): Station {
    let j = 0;
    while (j + 2 < stations.length && stations[j + 1].along <= metres) j++;
    const s = stations[j], t = stations[j + 1];
    return between(s, t, Math.max(0, Math.min(1, (metres - s.along) / Math.max(t.along - s.along, 1e-6))));
}

/**
 * Of each station, the most metres across that its sides reach on its left and its right, where a tight
 * bend stops them. An offset that shortens a step to nothing folds; the ends of a step share its limit.
 */
export function reachOf(stations: Station[]): Float64Array {
    const out = new Float64Array(2 * stations.length).fill(Infinity);
    for (let j = 0; j + 1 < stations.length; j++) {
        foldOf(stations, j, j + 1).forEach((fold, side) => {
            out[2 * j + side] = Math.min(out[2 * j + side], FOLD * fold);
            out[2 * j + 2 + side] = Math.min(out[2 * j + 2 + side], FOLD * fold);
        });
    }
    return out;
}

/** Of the steps from station j to k, the least metres across on the left and on the right where an offset shrinks to nothing. */
function foldOf(stations: Station[], j: number, k: number): [number, number] {
    const out: [number, number] = [Infinity, Infinity];
    for (let i = j; i < k; i++) {
        const s = stations[i], t = stations[i + 1], dx = t.x - s.x, dy = t.y - s.y, l = Math.hypot(dx, dy);
        const shorter = l > 0 ? ((t.ax - s.ax) * dx + (t.ay - s.ay) * dy) / l : 0;
        if (Math.abs(shorter) >= 1e-12) out[shorter < 0 ? 0 : 1] = Math.min(out[shorter < 0 ? 0 : 1], l / Math.abs(shorter));
    }
    return out;
}
