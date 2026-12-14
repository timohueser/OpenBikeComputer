// The stations along a line: points on its curve, a fresh sampling of the Hermite spans that the stamp
// cuts into chords, each with its height and its frame across the road.
import { metresPerUnit, mitre, type Line } from '../terrain/bins';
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
    /** The carriageway's half-width here. */
    h: number;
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
    const place = (v: number, u: number, x: number, y: number, z: number, t: number) => {
        const m = metresPerUnit(y), [h0, h1] = [half(v), half(v + 1)];
        out.push({
            x, y, z, ax: Math.sin(t) / m, ay: -Math.cos(t) / m, along, v, h: h0 + (h1 - h0) * u,
        });
    };
    for (let v = 0; v + 1 < n; v++) {
        const [ax, ay, bx, by] = [line.xy[2 * v], line.xy[2 * v + 1], line.xy[2 * v + 2], line.xy[2 * v + 3]], [z0, z1] = [line.z[v], line.z[v + 1]];
        const dx = bx - ax, dy = by - ay, metres = Math.hypot(dx, dy) * metresPerUnit((ay + by) / 2), rise = (z1 - z0) / (metres || 1);
        const [t0, t1] = [tangent(v), tangent(v + 1)], chord = Math.atan2(dy, dx), straight = Math.abs(angle(t0 - chord)) + Math.abs(angle(t1 - chord)) < 1e-3;
        const span = spanOf(dx, dy, t0, t1, z0, z1, line.plan?.grade[v] ?? rise, line.plan?.grade[v + 1] ?? rise, metres);
        const fine = straight ? Math.max(1, Math.ceil(metres / STEP_M)) : Math.max(8, Math.ceil(metres / FINE_M)), last = metres / fine;
        if (v === 0) place(0, 0, ax, ay, z0, t0);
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
            place(v, u, nx, ny, c?.z ?? z1, t);
        }
    }
    return out;
}

/** A station a share u of the way from s to t. */
export function between(s: Station, t: Station, u: number): Station {
    const mix = (a: number, b: number) => a + (b - a) * u;
    return {
        x: mix(s.x, t.x), y: mix(s.y, t.y), z: mix(s.z, t.z), ax: mix(s.ax, t.ax), ay: mix(s.ay, t.ay), along: mix(s.along, t.along), v: u < 1 ? s.v : t.v, h: mix(s.h, t.h),
    };
}

/** The station `metres` along stations of a line, at most at its ends. */
export function stationAt(stations: Station[], metres: number): Station {
    let j = 0;
    while (j + 2 < stations.length && stations[j + 1].along <= metres) j++;
    const s = stations[j], t = stations[j + 1];
    return between(s, t, Math.max(0, Math.min(1, (metres - s.along) / Math.max(t.along - s.along, 1e-6))));
}
