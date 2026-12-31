/**
 * The roads about a ride, from the feature tiles as the engine draws them: where the rider's side of the road is, and
 * the streets that carry the traffic. roads-worker.ts runs it.
 */
import PAINT from '../../../../../../data/trailview/road-paint.json' with { type: 'json' };
import { metresPerUnit } from '../frame/frame';
import type { Feature } from '../stream/features';
import { BRIDGE, features, PATH, ROAD, roadClass, surfaceName, TUNNEL, vertexKey, worldPoint, type Node } from '../terrain/bins';

/** A road of a tile: its points in world units (y south), with their heights and their rise per metre to the left. `oneway`:
 * 1 where the traffic only runs along the points, -1 where it only runs against them, else 0. */
interface Road { xy: number[]; z: number[]; bank?: number[]; half: number; name: string; paved: boolean; path: boolean; oneway: 1 | -1 | 0; ring: boolean; town: boolean }
/** A road at a point: the segment that ends at its vertex `v` and the share of it before the point, the way to it in metres east and north, and its unit direction along the asked one. */
interface Hit { road: Road; v: number; t: number; sign: 1 | -1; to: [number, number]; along: [number, number] }

/** What the traffic drives in one direction: a point each STREET_M metres along the middle of the road, in world units. */
export interface Street {
    xy: Float64Array;
    z: Float32Array;
    /** Rise per metre to the right. */
    bank: Float32Array;
    /** Half of the road's width in metres. */
    half: Float32Array;
    /** The speed of a car in m/s: that of the road, less in a bend and before it. */
    limit: Float32Array;
    /** How many of the cars of a main road this road has. */
    busy: number;
}
export const STREET_M = 4;

/** Road classes that carry traffic: the speed in km/h outside a town, how busy they are, and their rank. */
const TRAFFIC: Record<string, { kmh: number; busy: number; rank: number }> = {
    trunk: { kmh: 80, busy: 1, rank: 1 }, trunk_link: { kmh: 50, busy: 1, rank: 1 }, primary: { kmh: 72, busy: 1, rank: 2 }, primary_link: { kmh: 45, busy: 1, rank: 2 },
    secondary: { kmh: 68, busy: 0.9, rank: 3 }, secondary_link: { kmh: 45, busy: 0.9, rank: 3 }, tertiary: { kmh: 58, busy: 0.6, rank: 4 }, tertiary_link: { kmh: 45, busy: 0.6, rank: 4 },
    unclassified: { kmh: 45, busy: 0.3, rank: 5 }, residential: { kmh: 30, busy: 0.3, rank: 6 },
};
const TOWN_KMH = 45;
/** Two cars pass on a road at least this wide, as half of it in metres. */
const TWO_CARS_M = 2.4;
/** The side force that a driver takes in a bend, how hard a car brakes for it and how fast it picks up again, in m/s². */
const LEAN = 2.4, BRAKE = 1.8, PICK_UP = 1.2;

/** A road whose middle lies farther than this from the route, or that runs more than about 40° off it, is another road. */
const NEAR_M = 5, ALONG = 0.77;
/** The rider keeps this far from the edge of a paved road where half of it is at least WIDE_M, and to the middle of any other way. */
const EDGE_M = 1.2, WIDE_M = 2;
/** The points of a gap in the roads that the rider crosses straight on, such as the corner of a junction. */
const GAP = 20;
/** The points on each side that ease a change of the width, and that round the corners of the lane. */
const EASE = 10, ROUND = 3;

/** Cells of the grid of segments, in world units: about 50 m in the Alps. */
const CELL = 2 ** 11, CELLS = 2 ** 30 / CELL;
/** Two roads meet where their lines come this near, in metres. */
const MEET_M = 0.6;
/** The sharpest turn of a street at the end of a road, and of the exit from a roundabout against the way into it, in degrees. */
const SHARPEST = 115, STRAIGHT_ON = 60;
const PER_RANK = 12;
/** A street goes this far to both sides of the route's point, and a shorter one than SHORTEST_M carries no traffic. */
const REACH_M = 2200, SHORTEST_M = 900, SEED = 25;

const DEG = 180 / Math.PI;
const turned = (a: number, b: number) => Math.abs(((a - b + 540) % 360 + 360) % 360 - 180);

/** The triangular mean of `values` (`width` numbers per point) over `reach` points to each side. */
function eased(values: Float32Array, reach: number, width = 1): Float32Array {
    const out = new Float32Array(values.length), n = values.length / width;
    for (let i = 0; i < n; i++) {
        for (let k = 0; k < width; k++) {
            let sum = 0, weights = 0;
            for (let j = -reach; j <= reach; j++) {
                const at = Math.max(0, Math.min(n - 1, i + j)), weight = reach + 1 - Math.abs(j);
                sum += weight * values[width * at + k];
                weights += weight;
            }
            out[width * i + k] = sum / weights;
        }
    }
    return out;
}

/** The points of a tunnel's road lie at most this far apart, and the tube of a point is within TUBE_M of it: metres, and a tenth of the metres up or down. */
const TUNNEL_M = 4, TUBE_M = 2;

/** A tunnel draws the floor of its tubes, which can leave the height of its line. `tubes`: the two ends of each in world units, with their heights. */
function inTubes(road: Road, tubes: number[][]): Road {
    const { xy } = road, unit = metresPerUnit(xy[1]), out: Pick<Road, 'xy' | 'z' | 'bank'> = { xy: [], z: [], bank: [] }, reach = TUBE_M / unit;
    for (let v = 1; v < road.z.length; v++) {
        const at = (values: number[] | undefined, t: number) => (values ? values[v - 1] + t * (values[v] - values[v - 1]) : 0), [ax, ay, bx, by] = xy.slice(2 * v - 2, 2 * v + 2);
        const near = tubes.filter(([px, py, , qx, qy]) => Math.max(px, qx) > Math.min(ax, bx) - reach && Math.min(px, qx) < Math.max(ax, bx) + reach && Math.max(py, qy) > Math.min(ay, by) - reach && Math.min(py, qy) < Math.max(ay, by) + reach);
        const steps = Math.max(1, Math.ceil(Math.hypot(bx - ax, by - ay) * unit / TUNNEL_M));
        for (let k = v === 1 ? 0 : 1; k <= steps; k++) {
            const t = k / steps, x = ax + t * (bx - ax), y = ay + t * (by - ay), z = at(road.z, t);
            let floor = z, least = TUBE_M;
            for (const [px, py, pz, qx, qy, qz] of near) {
                const dx = qx - px, dy = qy - py, u = Math.max(0, Math.min(1, ((x - px) * dx + (y - py) * dy) / (dx * dx + dy * dy || 1))), height = pz + u * (qz - pz);
                const off = Math.hypot(px + u * dx - x, py + u * dy - y) * unit + Math.abs(height - z) / 10;
                if (off < least) [least, floor] = [off, height];
            }
            out.xy.push(x, y);
            out.z.push(floor);
            out.bank!.push(at(road.bank as number[] | undefined, t));
        }
    }
    return { ...road, ...out };
}

/** The ways with a one-way rule: the keys of the two ends of each of their segments, with the way of the traffic as `Road.oneway`. */
function onewaysOf(list: Feature[], tile: Node): Map<string, 1 | -1> {
    const ways = new Map<string, 1 | -1>();
    for (const { tags: { oneway }, parts } of list) {
        if (!PAINT.oneway.includes(oneway)) continue;
        for (const { xy } of parts) for (let v = 1; v < xy.length / 2; v++) ways.set(`${worldPoint(tile, xy, v - 1)} ${worldPoint(tile, xy, v)}`, oneway === '-1' || oneway === 'reverse' ? -1 : 1);
    }
    return ways;
}

/** The roads of a tile, as `terrain/bins.ts` gives them to the stamps. */
export function tileRoads(list: Feature[], tile: Node): Road[] {
    // A line has no tags. It keeps the points of its way in their order, with those of its curves between them.
    const oneways = onewaysOf(list, tile);
    const tubes = list.filter(({ kind }) => kind === 'tunnel-tube').flatMap(({ parts }) => parts.flatMap(({ xy, z }) => (z ? [[...worldPoint(tile, xy, 0), z[0], ...worldPoint(tile, xy, 1), z[1]]] : [])));
    return features(list, tile).lines.filter(({ kind }) => kind === ROAD || kind === PATH || kind === BRIDGE || kind === TUNNEL).map(line => {
        const surface = surfaceName(line), name = roadClass(line), road: Road = {
            xy: line.xy, z: line.z, bank: line.plan?.bank, half: line.h, name, paved: surface === 'main' || surface === 'road' || surface === 'oneway',
            path: line.kind === PATH || ['path', 'footway', 'cycleway', 'bridleway', 'steps', 'pedestrian', 'via_ferrata'].includes(name),
            oneway: oneways.get(`${vertexKey(line, 0)} ${vertexKey(line, line.anchors?.indexOf(true, 1) ?? 1)}`) ?? (line.roundabout ? 1 : 0), ring: !!line.roundabout, town: !!line.sidewalks?.some(Boolean),
        };
        return line.kind === TUNNEL && tubes.length ? inTubes(road, tubes) : road;
    });
}

export class Roads {
    private readonly cells = new Map<number, number[]>();

    constructor(private readonly roads: Road[]) {
        roads.forEach(({ xy }, r) => {
            const reach = NEAR_M / metresPerUnit(xy[1]);
            for (let v = 1; v < xy.length / 2; v++) {
                const [ax, ay, bx, by] = [xy[2 * v - 2], xy[2 * v - 1], xy[2 * v], xy[2 * v + 1]];
                for (let cx = Math.floor((Math.min(ax, bx) - reach) / CELL); cx <= (Math.max(ax, bx) + reach) / CELL; cx++) {
                    for (let cy = Math.floor((Math.min(ay, by) - reach) / CELL); cy <= (Math.max(ay, by) + reach) / CELL; cy++) {
                        const key = cx * CELLS + cy, cell = this.cells.get(key);
                        if (cell) cell.push(r, v); else this.cells.set(key, [r, v]);
                    }
                }
            }
        });
    }

    /** Calls `take` with each segment within `metres` of a point: its road, its end vertex, the way to its nearest point in metres east and north, and the share of it before that point. */
    private around(x: number, y: number, metres: number, take: (road: Road, v: number, to: [number, number], distance: number, t: number) => void): void {
        const cell = this.cells.get(Math.floor(x / CELL) * CELLS + Math.floor(y / CELL)) ?? [], unit = metresPerUnit(y);
        for (let k = 0; k < cell.length; k += 2) {
            const road = this.roads[cell[k]], v = cell[k + 1], { xy } = road, ax = xy[2 * v - 2], ay = xy[2 * v - 1], dx = xy[2 * v] - ax, dy = xy[2 * v + 1] - ay;
            const t = Math.max(0, Math.min(1, ((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy || 1))), to: [number, number] = [(ax + t * dx - x) * unit, -(ay + t * dy - y) * unit];
            const distance = Math.hypot(to[0], to[1]);
            if (distance <= metres) take(road, v, to, distance, t);
        }
    }

    /** The road under point `i` of `route` that runs its way. The road of the point before wins over one that is as near. */
    private under(route: Float64Array, i: number, last?: Road): Hit | undefined {
        const a = 2 * Math.max(0, i - 2), b = 2 * Math.min(route.length / 2 - 1, i + 2), east = route[b] - route[a], north = route[a + 1] - route[b + 1], long = Math.hypot(east, north) || 1;
        let best: Hit | undefined, least = Infinity;
        this.around(route[2 * i], route[2 * i + 1], NEAR_M, (road, v, to, distance, t) => {
            const { xy } = road, dx = xy[2 * v] - xy[2 * v - 2], dy = xy[2 * v - 1] - xy[2 * v + 1], length = Math.hypot(dx, dy);
            if (!length) return;
            const cos = (dx * east + dy * north) / long / length, score = distance + (road === last ? 0 : 0.5) + (road.path ? 1 : 0);
            if (Math.abs(cos) < ALONG || score >= least) return;
            const sign = cos > 0 ? 1 : -1;
            [least, best] = [score, { road, v, t, sign, to, along: [sign * dx / length, sign * dy / length] }];
        });
        return best;
    }

    /**
     * Where the rider keeps at points `from` to `to` of `route` (world units): the metres east and north from the point,
     * and the height of the road there, NaN where no road is. That is near the edge of a paved road that is wide enough
     * for oncoming traffic, else the middle of the way.
     */
    lane(route: Float64Array, from: number, to: number, left: boolean): Float32Array {
        const first = Math.max(0, from - 2 * GAP), end = Math.min(route.length / 2, to + 2 * GAP), n = end - first;
        const offsets = new Float32Array(n), hits: (Hit | undefined)[] = [];
        for (let i = 0; i < n; i++) {
            const hit = this.under(route, first + i, hits[i - 1]?.road);
            hits.push(hit);
            offsets[i] = hit ? (hit.road.paved && !hit.road.path && hit.road.half >= WIDE_M ? hit.road.half - EDGE_M : 0) : offsets[i - 1] ?? 0;
        }
        const wide = eased(offsets, EASE), lane = new Float32Array(3 * n).map((_, k) => (k % 3 === 2 ? NaN : 0));
        for (let i = 0, known = -1; i < n; i++) {
            const hit = hits[i];
            if (!hit) continue;
            const { road: { z, bank }, v, t, sign, to: way, along } = hit, offset = left ? -wide[i] : wide[i], at = (values: number[]) => values[v - 1] + t * (values[v] - values[v - 1]);
            lane.set([way[0] + along[1] * offset, way[1] - along[0] * offset, at(z) - (bank ? sign * at(bank) * offset : 0)], 3 * i);
            if (known >= 0 && i - known > 1 && i - known <= GAP) for (let j = known + 1; j < i; j++) {
                const t = (j - known) / (i - known);
                for (const k of [0, 1, 2]) lane[3 * j + k] = lane[3 * known + k] * (1 - t) + lane[3 * i + k] * t;
            }
            known = i;
        }
        return eased(lane, ROUND, 3).slice(3 * (from - first), 3 * (to - first));
    }

    /** The streets under points `from` to `to` of `route`, one for each direction that has traffic. */
    streets(route: Float64Array, from: number, to: number): Street[] {
        const streets: Street[] = [];
        for (let i = from; i < to; i += SEED) {
            const hit = this.under(route, i);
            if (!hit || !carries(hit.road) || hit.road.ring) continue;
            for (const travel of [1, -1] as const) {
                const sign = (hit.sign * travel) as 1 | -1;
                if (hit.road.oneway * sign < 0) continue;
                if (streets.some(street => holds(street, route[2 * i], route[2 * i + 1], [hit.along[0] * travel, hit.along[1] * travel]))) continue;
                const ahead = this.walk(hit.road, sign > 0 ? hit.v : hit.v - 1, sign, 1), behind = this.walk(hit.road, sign > 0 ? hit.v - 1 : hit.v, -sign as 1 | -1, -1);
                const street = made([...behind.reverse().map(([road, v, s]): Stop => [road, v, -s as 1 | -1]), ...ahead]);
                if (street) streets.push(street);
            }
        }
        return streets;
    }

    /** Follows the road from the end `v` of a segment on with (`way` 1) or against the traffic, and at its end the road that goes on best. */
    private walk(road: Road, v: number, sign: 1 | -1, way: 1 | -1): Stop[] {
        const stops: Stop[] = [], { xy } = road, back = v - sign;
        let metres = 0, around = 0, entry = 0, heading = Math.atan2(xy[2 * v] - xy[2 * back], xy[2 * back + 1] - xy[2 * v + 1]) * DEG;
        while (metres < REACH_M && around < 300) {
            const x = road.xy[2 * v], y = road.xy[2 * v + 1], last = stops.at(-1);
            if (last) {
                const dx = x - last[0].xy[2 * last[1]], dy = y - last[0].xy[2 * last[1] + 1], step = Math.hypot(dx, dy) * metresPerUnit(y);
                metres += step;
                if (road.ring) around += step;
                if (step > MEET_M) heading = Math.atan2(dx, -dy) * DEG;
            }
            stops.push([road, v, sign]);
            const leave: Turn | undefined = road.ring ? this.next(x, y, entry, way, STRAIGHT_ON, other => !other.ring) : undefined;
            if (!leave && v + sign >= 0 && v + sign < road.z.length) {
                v += sign;
                continue;
            }
            const from = road, turn = leave ?? this.next(x, y, heading, way, SHARPEST, other => other !== from || other.ring);
            if (!turn) break;
            if (turn.road.ring && !road.ring) [entry, around] = [heading, 0];
            if (!turn.road.ring) around = 0;
            ({ road, v, sign } = turn);
        }
        return stops;
    }

    /** Where the traffic goes on from a point where a road ends: the road with the least turn and the nearest rank. */
    private next(x: number, y: number, heading: number, way: 1 | -1, sharpest: number, take: (road: Road) => boolean): Turn | undefined {
        let best: Turn | undefined, least = Infinity;
        const unit = metresPerUnit(y);
        this.around(x, y, MEET_M, (road, v) => {
            if (!carries(road) || !take(road)) return;
            const { xy } = road, far = (w: number) => Math.hypot(xy[2 * w] - x, xy[2 * w + 1] - y) * unit;
            for (const sign of [1, -1] as const) {
                if (road.oneway * sign * way < 0) continue;
                let w = sign > 0 ? v : v - 1;
                while (w >= 0 && w < road.z.length && far(w) < MEET_M) w += sign;
                if (w < 0 || w >= road.z.length) continue;
                let sight = w;
                while (sight + sign >= 0 && sight + sign < road.z.length && far(sight) < STREET_M) sight += sign;
                const turn = turned(Math.atan2(xy[2 * sight] - x, y - xy[2 * sight + 1]) * DEG, heading), cost = turn + PER_RANK * TRAFFIC[road.name].rank;
                if (turn <= sharpest && cost < least) [least, best] = [cost, { road, v: w, sign }];
            }
        });
        return best;
    }
}

/** A vertex of a road on a street, and whether the street runs along the road's points or against them. */
type Stop = [Road, number, 1 | -1];
interface Turn { road: Road; v: number; sign: 1 | -1 }

const carries = (road: Road) => Object.hasOwn(TRAFFIC, road.name) && road.paved && !road.path && road.half >= TWO_CARS_M;

/** Whether a street passes a point in a direction (east, north). */
function holds({ xy }: Street, x: number, y: number, [east, north]: [number, number]): boolean {
    const near = (NEAR_M / metresPerUnit(y)) ** 2;
    for (let i = 1; i < xy.length / 2; i++) {
        const dx = xy[2 * i] - x, dy = xy[2 * i + 1] - y;
        if (dx * dx + dy * dy < near && (xy[2 * i] - xy[2 * i - 2]) * east - (xy[2 * i + 1] - xy[2 * i - 1]) * north > 0) return true;
    }
    return false;
}

/** The street through `stops`, with even points and round corners. Undefined where it is too short for traffic. */
function made(stops: Stop[]): Street | undefined {
    const along = [0];
    for (let i = 1; i < stops.length; i++) {
        const [a, v] = stops[i - 1], [b, w] = stops[i];
        along.push(along[i - 1] + Math.hypot(b.xy[2 * w] - a.xy[2 * v], b.xy[2 * w + 1] - a.xy[2 * v + 1]) * metresPerUnit(b.xy[2 * w + 1]));
    }
    const length = along[along.length - 1], n = Math.floor(length / STREET_M) + 1;
    if (length < SHORTEST_M) return undefined;
    const raw = new Float64Array(2 * n), z = new Float32Array(n), bank = new Float32Array(n), half = new Float32Array(n), limit = new Float32Array(n);
    let busy = 0;
    for (let i = 0, k = 1; i < n; i++) {
        const metres = i * STREET_M;
        while (k < stops.length - 1 && along[k] < metres) k++;
        const [a, v, sa] = stops[k - 1], [b, w, sb] = stops[k], t = Math.max(0, Math.min(1, (metres - along[k - 1]) / (along[k] - along[k - 1] || 1))), mix = (p: number, q: number) => p + t * (q - p);
        raw[2 * i] = mix(a.xy[2 * v], b.xy[2 * w]);
        raw[2 * i + 1] = mix(a.xy[2 * v + 1], b.xy[2 * w + 1]);
        z[i] = mix(a.z[v], b.z[w]);
        bank[i] = -mix(sa * (a.bank?.[v] ?? 0), sb * (b.bank?.[w] ?? 0));
        half[i] = b.half;
        limit[i] = Math.min(TRAFFIC[b.name].kmh, b.town ? TOWN_KMH : Infinity) / 3.6;
        busy += TRAFFIC[b.name].busy / n;
    }
    const xy = raw.slice();
    for (let i = 2; i < n - 2; i++) for (const k of [0, 1]) xy[2 * i + k] = (raw[2 * i - 4 + k] + 2 * raw[2 * i - 2 + k] + 3 * raw[2 * i + k] + 2 * raw[2 * i + 2 + k] + raw[2 * i + 4 + k]) / 9;
    const heading = (i: number) => Math.atan2(xy[2 * i + 2] - xy[2 * i], xy[2 * i + 1] - xy[2 * i + 3]) * DEG;
    for (let i = 2; i < n - 3; i++) {
        const bend = turned(heading(i + 1), heading(i - 2)) / DEG / (3 * STREET_M);
        limit[i] = Math.min(limit[i], Math.max(2.5, Math.sqrt(LEAN / Math.max(bend, 1e-4))));
    }
    for (let i = n - 2; i >= 0; i--) limit[i] = Math.min(limit[i], Math.sqrt(limit[i + 1] ** 2 + 2 * BRAKE * STREET_M));
    for (let i = 1; i < n; i++) limit[i] = Math.min(limit[i], Math.sqrt(limit[i - 1] ** 2 + 2 * PICK_UP * STREET_M));
    return { xy, z, bank, half, limit, busy };
}
