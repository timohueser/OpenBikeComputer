// The tunnels of a node: the bore along each tunnel line, with its road, its walls, its arch and its
// lamps; and where a tunnel meets the ground, a portal: a facade with an arched opening across the road
// and a box of the bore into the hill. The stamps hold the road on the ground into the portal and the
// hill over the bore behind it, and the terrain draws no ground in the box: the box hides the slope
// between. Where the terrain draws coarser than level 17, that slope reaches past the box, and a dark
// void fills the opening. At an end that the bake's `tunnel-end` closes (`shut` of bins.ts: a free part with
// no collar), a dark face that always draws closes the bore, as a part's closed end has, so the eye inside
// sees no sky past it.
import { LIFT_M, metresPerUnit, PATH, portalDepth, RAIL_CODE, TUNNEL, tunnelMouths, type Line } from '../terrain/bins';
import { ROAD_PORTAL } from './clearance';
import { BORE, curveStops, INSIDE, LAMP, MeshBuilder, PAINT, paintOf, posts, rgb, station, VOID, type Corner, type Station } from './mesh';
import type { Owns } from './node';
import { TileMap } from '../stream/features';

/** A portal of a road and of a path: the bore's margin past the road and the facade's wings past the opening. */
const PATH_PORTAL = { margin: 0.3, wings: 1.2 };
/** A road's bore: the kerb's height, and its lamps' length and spacing. */
const KERB_M = 0.15, LAMP_M = 1.2, LAMPS_M = 10;
/** The arch springs at this share of the bore's height; the void stands this far in. */
const SPRING = 0.6;
export const VOID_M = 0.7;
/**
 * The facade's thickness, the box's walls and roof, and how deep the facade stands in the ground. The
 * facade's top is flush with the roof, under COVER_M of the road solver: a road over a tunnel hides both.
 */
const FACADE_M = 0.6, WALL_M = ROAD_PORTAL.wall, SINK_M = 1;
/** Segments of the arch. */
const ARCH = 8;

const FACADE = rgb('#a5a299'), BOX = rgb('#8f8c84'), DARK = rgb('#0a0a0b', VOID), SHUT = rgb('#0a0a0b');
const ROCK_FACADE = rgb('#77716a'), ROCK_BOX = rgb('#6a655e');
const TILES = rgb('#dcdad3', BORE), ARCH_LINING = rgb('#7f7e7a', BORE), WALK = rgb('#a3a19b', BORE), LIGHT = rgb('#fff3d6', LAMP);
const ROCK = rgb('#6f6a62', BORE | INSIDE), ROCK_FLOOR = rgb('#7d7262', BORE), LINING = rgb('#8a877f', BORE);
const PASSAGE = rgb('#726f67', BORE | INSIDE);

/** The half-width of a tunnel's bore, to its walls. */
export function boreHalf(line: Line): number {
    const half = line.h + (line.deck! > 3 ? ROAD_PORTAL : PATH_PORTAL).margin;
    if (!line.portalRoom) return half;
    const space = Math.min(...line.portalRoom[0], ...line.portalRoom[1]) - WALL_M;
    return Math.min(half, Math.max(line.h / 2, space));
}

/** Two tracks in one bore: their tunnels' ends that meet the ground lie at most this far apart, side by side. */
const TWIN_M = 8;

/**
 * A portal over two tracks: the move of its middle to the left of the way into the tunnel and the widening
 * of each side, in metres; null for the end whose twin draws the portal.
 */
export type Twin = { shift: number; widen: number } | null;

/** The twins of each tile's lines, made once: each node of the tile reads them. */
const paired = new TileMap<Line[], Map<Line, [Twin?, Twin?]>>();

/**
 * Per tunnel line of a track, the twins of its two ends that meet the ground: two such ends of two tracks'
 * tunnels that lie side by side within TWIN_M and lead the same way are one portal, which the end that
 * comes first by its point draws. The nearest pairs pair first, and an end has at most one twin.
 */
export function twins(lines: Line[]): Map<Line, [Twin?, Twin?]> {
    const known = paired.get(lines);
    if (known) return known;
    const ends = tunnelMouths(lines, line => line.code >= RAIL_CODE);
    const pairs: { a: (typeof ends)[number]; b: (typeof ends)[number]; d: number; across: number }[] = [];
    for (const a of ends) for (const b of ends) {
        if (a.line === b.line || a.x > b.x || (a.x === b.x && a.y >= b.y)) continue;
        const unit = metresPerUnit(a.y), ox = (b.x - a.x) * unit, oy = (b.y - a.y) * unit, d = Math.hypot(ox, oy);
        if (d <= TWIN_M && a.ux * b.ux + a.uy * b.uy >= 0.9) pairs.push({ a, b, d, across: ox * a.uy - oy * a.ux });
    }
    const out = new Map<Line, [Twin?, Twin?]>(), taken = new Set<(typeof ends)[number]>();
    for (const { a, b, across } of pairs.sort((p, q) => p.d - q.d)) {
        if (taken.has(a) || taken.has(b)) continue;
        taken.add(a).add(b);
        (out.get(a.line) ?? out.set(a.line, [undefined, undefined]).get(a.line)!)[a.end] = { shift: across / 2, widen: Math.abs(across) / 2 };
        (out.get(b.line) ?? out.set(b.line, [undefined, undefined]).get(b.line)!)[b.end] = null;
    }
    paired.set(lines, out);
    return out;
}

type Head = { floor: number; shift: number; half: number; depth: number; room: number[]; drop: number[] };
type Opening = { head?: Head; open: number[]; depth: number; merge: boolean };
const openingsByTile = new TileMap<Line[], Map<Line, Opening[]>>();

/** Staggered road bores may overlap so far that no pier fits between the lanes. Carry one
 * continuous arch from the foremost mouth over the others. Each floor and terrain cut stays
 * with its own alignment, as do the linings where the bores separate underground. */
export function roadOpenings(lines: Line[]): Map<Line, Opening[]> {
    const known = openingsByTile.get(lines);
    if (known) return known;
    const out = new Map<Line, Opening[]>();
    openingsByTile.set(lines, out);
    const mouths = tunnelMouths(lines, l => l.deck! > 3 && l.code < RAIL_CODE && !!l.parts?.includes('none'))
        .sort((a, b) => a.x - b.x || a.y - b.y || a.z - b.z);
    if (mouths.length < 2) return out;
    type Mouth = typeof mouths[number];
    const project = (a: Mouth, b: Pick<Mouth, 'x' | 'y'>) => {
        const unit = metresPerUnit(a.y), x = (b.x - a.x) * unit, y = (b.y - a.y) * unit;
        return { along: x * a.ux + y * a.uy, across: x * a.uy - y * a.ux };
    };
    // Check compatibility across the whole group even when only adjacent openings touch.
    const groups = new Map(mouths.map(m => [m, [m]]));
    const compatible = (a: Mouth, b: Mouth) => a.line !== b.line && Math.abs(a.z - b.z) <= 1
        && a.ux * b.ux + a.uy * b.uy > 0.98 && Math.abs(project(a, b).along) <= portalDepth(a.y);
    for (const a of mouths) for (const b of mouths) {
        if (!compatible(a, b)) continue;
        const { across } = project(a, b);
        if (Math.abs(across) >= a.line.h + b.line.h - Math.min(a.line.h, b.line.h) / 3) continue;
        const left = groups.get(a)!, right = groups.get(b)!;
        if (left === right || !left.every(m => right.every(n => compatible(m, n)))) continue;
        left.push(...right);
        for (const m of right) groups.set(m, left);
    }
    for (const group of new Set(groups.values())) {
        if (group.length < 2) continue;
        const a = group.reduce((a, b) => project(a, b).along < 0 ? b : a);
        const depth = portalDepth(a.y) + Math.max(...group.map(m => project(a, m).along));
        let floor = Infinity;
        // Bound both edges of the actual strips, including the first cross-section beyond the back.
        // A narrower bore need not own either outer edge, even when its centre lies further out.
        const spans = group.map(m => {
            const { along, across } = project(a, m), h = boreHalf(m.line);
            const edges = [h - across, h + across], stops = curveStops(m.line);
            if (m.end) stops.reverse();
            for (const p of stops) {
                const q = project(a, p);
                const radius = h * metresPerUnit(a.y) * Math.abs(p.ax * a.uy - p.ay * a.ux);
                edges[0] = Math.max(edges[0], radius - q.across);
                edges[1] = Math.max(edges[1], radius + q.across);
                floor = Math.min(floor, p.z - LIFT_M);
                if (q.along >= depth) break;
            }
            return { m, along, across, edges };
        });
        const limits = [0, 1].map(i => spans.reduce((p, q) => p.edges[i] >= q.edges[i] ? p : q));
        const half = (limits[0].edges[0] + limits[1].edges[1]) / 2, shift = half - limits[0].edges[0];
        const room = limits.map(({ m, across }, i) => Math.max(half, (m.line.portalRoom?.[m.end][i] ?? Infinity) + (i ? 1 : -1) * (across - shift)));
        const drop = limits.map(({ m }, i) => m.line.portalDrop?.[m.end][i] ?? 0);
        // Do not put an inner wall down the carriageway where two bores become one.
        const far = (m: Mouth) => m.end ? 0 : m.line.xy.length - 2;
        const x = a.line.xy[far(a)], y = a.line.xy[far(a) + 1];
        const merge = group.every(m => m.line.xy[far(m)] === x && m.line.xy[far(m) + 1] === y);
        // The individual linings overlap the back of the shared arch, including on a slight bend.
        for (const { m, along } of spans) {
            const open = limits.flatMap((s, i) => s.m === m ? [] : [(i ? 1 : -1) * (m.end ? -1 : 1)]);
            const head = m === a ? { floor, shift, half, depth, room, drop } : undefined;
            (out.get(m.line) ?? out.set(m.line, []).get(m.line)!)[m.end] = { head, open, depth: depth - along - WALL_M * 2, merge };
        }
    }
    return out;
}

/** The length of segment `v` of a line in metres. */
const segment = (line: Line, v: number) => Math.hypot(line.xy[2 * v + 2] - line.xy[2 * v], line.xy[2 * v + 3] - line.xy[2 * v + 1]) * metresPerUnit(line.xy[2 * v + 1]);

/**
 * The box of a tunnel's portal at vertex `from` toward vertex `to`, in which the terrain draws nothing:
 * its depth, its half-width to the middle of its walls, the heights of its roof's top and of the bore's
 * floor at the facade, and the rise of both per metre into the tunnel. The ground under the floor draws,
 * so no gap opens under the threshold. The rise is the least from the facade to a vertex in the box, so
 * that the box's foot stays under the floor where the tunnel steepens, and the roof rises at the facade
 * until it clears the crown at each vertex: the vault hides the ground over it. A box ends at the other
 * end of a shorter tunnel if that end is a portal.
 */
export function portalBox(line: Line, from: number, to: number, widen = 0): [number, number, number, number, number] {
    const step = Math.sign(to - from), z = line.z[from], depth = portalDepth(line.xy[2 * from + 1]), places: [number, number][] = [];
    for (let v = from, s = 0; v !== to && s < depth; v += step) {
        s = Math.min(depth, s + segment(line, Math.min(v, v + step)));
        places.push([s, along(line, from, to, s).z - z]);
    }
    const rise = Math.min(...places.map(([s, dz]) => dz / s)), lift = Math.max(0, ...places.map(([s, dz]) => dz - rise * s - WALL_M));
    const end = places[places.length - 1][0], portal = line.abut![step > 0 ? 1 : 0];
    const half = boreHalf(line) + widen, room = line.portalRoom?.[step > 0 ? 0 : 1];
    const cut = room ? (half + Math.min(half + WALL_M, ...room)) / 2 : half + WALL_M / 2;
    return [portal ? end : depth, cut, z + line.deck! + WALL_M + lift, z + LIFT_M, rise];
}

/** The outline of a bore from its left foot over the arch to its right foot. */
function outline(half: number, height: number): Corner[] {
    const spring = SPRING * height, arch: Corner[] = [];
    for (let k = 0; k <= ARCH; k++) {
        const a = Math.PI * (1 - k / ARCH);
        arch.push([half * Math.cos(a), spring + (height - spring) * Math.sin(a)]);
    }
    return arch;
}

/** The station `s` metres along a line from vertex `from` toward vertex `to`, across to the left of that way. */
function along(line: Line, from: number, to: number, s: number): Station {
    const step = Math.sign(to - from);
    let v = from, rest = s;
    for (;;) {
        const w = v + step, dx = line.xy[2 * w] - line.xy[2 * v], dy = line.xy[2 * w + 1] - line.xy[2 * v + 1];
        const unit = metresPerUnit(line.xy[2 * v + 1]), length = Math.hypot(dx, dy) * unit;
        if (rest <= length || w === to) {
            const u = Math.min(1, rest / (length || 1)), l = Math.hypot(dx, dy) || 1;
            // Left of the way into the tunnel.
            return { x: line.xy[2 * v] + dx * u, y: line.xy[2 * v + 1] + dy * u, z: line.z[v] + (line.z[w] - line.z[v]) * u, ax: dy / l / unit, ay: -dx / l / unit };
        }
        rest -= length;
        v = w;
    }
}

/** The tunnels of a node, of the lines that `keep` takes. A bore follows the curve of the road that runs into it. */
export function tunnels(b: MeshBuilder, lines: Line[], owns: Owns, keep: (line: Line) => boolean = () => true): void {
    const twin = twins(lines), entrances = roadOpenings(lines);
    for (const line of lines) {
        if (line.kind !== TUNNEL || !line.abut || !keep(line)) continue;
        const n = line.z.length, road = line.deck! > 3, size = road ? ROAD_PORTAL : PATH_PORTAL;
        const stops = curveStops(line), openings = entrances.get(line), start = openings?.[0], end = openings?.[1];
        if (line.ramp) {
            if (owns(stops[0].x, stops[0].y)) ramp(b, stops, boreHalf(line), WALL_M, true);
            continue;
        }
        for (let k = 0; k + 1 < stops.length; k++) if (owns(stops[k].x, stops[k].y)) {
            const s = stops[k], t = stops[k + 1];
            const shared = start && t.along <= start.depth ? start : end && stops.at(-1)!.along - s.along <= end.depth ? end : undefined;
            const opening = shared ?? (start?.merge ? start : end?.merge ? end : undefined);
            bore(b, s, t, line, boreHalf(line), road, t.along - s.along, opening?.open, !!shared);
        }
        for (const [end, from, to] of [[0, 0, n - 1], [1, n - 1, 0]]) {
            const x = line.xy[2 * from], y = line.xy[2 * from + 1];
            const pair = twin.get(line)?.[end];
            if (!owns(x, y)) continue;
            if (line.abut[end] && pair !== null) {
                const opening = openings?.[end];
                if (!opening || opening.head) portal(b, line, from, to, size, road, pair, opening?.head);
                if (!road) approach(b, lines, line, from);
            }
            if (line.shut?.[end]) {
                const w = from + Math.sign(to - from);
                fan(b, along(line, from, to, 0), boreHalf(line), line.deck!, SHUT, [line.xy[2 * w] - x, y - line.xy[2 * w + 1], 0]);
            }
        }
    }
}

/** A steep footway climbing out of an underpass retains the sides of the cut until it levels out. */
function approach(b: MeshBuilder, lines: Line[], line: Line, from: number): void {
    const x = line.xy[2 * from], y = line.xy[2 * from + 1];
    for (const path of lines) {
        if (path.kind !== PATH) continue;
        const n = path.z.length, first = path.xy[0] === x && path.xy[1] === y;
        if (!first && (path.xy[2 * n - 2] !== x || path.xy[2 * n - 1] !== y)) continue;
        const v = first ? 0 : n - 1, step = first ? 1 : -1, stops = [station(path, v)];
        for (let w = v + step, m = 0; w >= 0 && w < n; w += step) {
            const d = segment(path, Math.min(w, w - step));
            m += d;
            if (m > 20 || path.z[w] - path.z[w - step] < d * 0.1) break;
            stops.push(station(path, w));
        }
        if (stops.at(-1)!.z - stops[0].z <= line.deck!) continue;
        const head = station(line, from), direction = from === 0 ? -step : step;
        stops[0] = { ...head, ax: head.ax * direction, ay: head.ay * direction };
        ramp(b, stops, Math.max(path.h, boreHalf(line)), line.deck!, false);
    }
}

/** Retaining walls meet the pavement flush at the high end. Surface paths already have a floor. */
function ramp(b: MeshBuilder, stops: Station[], half: number, rise: number, floor: boolean): void {
    const top = Math.max(stops[0].z, stops.at(-1)!.z);
    const height = (s: Station) => Math.min(Math.max(0, top - s.z) + 0.08, rise);
    for (let k = 1; k < stops.length; k++) {
        const s = stops[k - 1], t = stops[k];
        if (floor) b.strip(s, t, [half, LIFT_M], [-half, LIFT_M], ROCK_FLOOR, [0, 1]);
        for (const side of [-1, 1]) {
            const x = side * half, edge = side * (half + WALL_M);
            const face = (a: number, c: number, bottom: boolean, dir: Corner, colour: number) => {
                const at = (p: Station, w: number, low: boolean) => b.at(p, [w, low ? -SINK_M : height(p)], colour);
                b.quad([at(s, a, bottom), at(s, c, false), at(t, c, false), at(t, a, bottom)], b.outward(s, t, dir));
            };
            face(x, x, true, [-side, 0], ROCK_BOX);
            face(x, edge, false, [0, 1], ROCK_FACADE);
            face(edge, edge, true, [side, 0], ROCK_BOX);
            for (const p of [s, t]) if (p === stops[0] || p === stops.at(-1)) {
                const q = p === s ? t : s;
                b.quad([b.at(p, [x, -SINK_M], ROCK_BOX), b.at(p, [x, height(p)], ROCK_BOX), b.at(p, [edge, height(p)], ROCK_BOX), b.at(p, [edge, -SINK_M], ROCK_BOX)], [p.x - q.x, q.y - p.y, 0]);
            }
        }
    }
}

/** A fan over a bore's outline at station s, facing `out` (east, north, up). */
function fan(b: MeshBuilder, s: Station, half: number, height: number, colour: number, out: [number, number, number]): void {
    const centre = b.at(s, [0, SPRING * height / 2], colour);
    const rim = [[half, 0] as Corner, ...outline(half, height).reverse(), [-half, 0] as Corner].map(c => b.at(s, c, colour));
    rim.forEach((v, k) => b.triangle(centre, v, rim[(k + 1) % rim.length], out));
}

function portal(b: MeshBuilder, line: Line, from: number, to: number, size: typeof PATH_PORTAL, road: boolean, pair = { shift: 0, widen: 0 }, head?: Head): void {
    const at = (s: number) => {
        const st = along(line, from, to, s);
        if (head) {
            const start = along(line, from, to, 0);
            return { ...start, z: st.z, x: start.x + start.ax * head.shift - start.ay * s, y: start.y + start.ay * head.shift + start.ax * s };
        }
        return { ...st, x: st.x + st.ax * pair.shift, y: st.y + st.ay * pair.shift };
    };
    const front = at(0), face = at(FACADE_M), inside = at(VOID_M), back = at(head?.depth ?? portalDepth(line.xy[2 * from + 1]));
    const half = head?.half ?? boreHalf(line) + pair.widen, height = line.deck!, top = height + WALL_M;
    const room = head?.room ?? line.portalRoom?.[from ? 1 : 0], drop = head?.drop ?? line.portalDrop?.[from ? 1 : 0];
    const foot = (side: number) => -SINK_M - Math.max(0, drop?.[side > 0 ? 1 : 0] ?? 0);
    const wing = (side: number) => side * Math.min(half + size.wings, room?.[side > 0 ? 1 : 0] ?? Infinity);
    const facade = road ? FACADE : ROCK_FACADE, body = road ? BOX : ROCK_BOX, arch = outline(half, height);
    // Out of the tunnel, east, north and up.
    const ex = front.x - inside.x, ey = front.y - inside.y, el = Math.hypot(ex, ey) || 1, away: [number, number, number] = [ex / el, -ey / el, 0];
    const quad = (s: Station, corners: Corner[], colour: number, dir: [number, number, number]) => b.quad(corners.map(c => b.at(s, c, colour)) as [number, number, number, number], dir);
    // Close the sill below the floor where a sloping approach meets the opening at an angle.
    const sill = head ? head.floor - front.z : LIFT_M;
    quad(front, [[-half, -SINK_M], [half, -SINK_M], [half, sill], [-half, sill]], body, away);
    // The facade, out and in: the wings beside the opening and the wall over the arch; then its top and its ends.
    for (const [st, dir] of [[front, away], [face, [-away[0], -away[1], 0]]] as [Station, [number, number, number]][]) {
        for (const side of [1, -1]) quad(st, [[side * half, foot(side)], [wing(side), foot(side)], [wing(side), top], [side * half, top]], facade, dir);
        for (let k = 0; k < ARCH; k++) quad(st, [arch[k], arch[k + 1], [arch[k + 1][0], top], [arch[k][0], top]], facade, dir);
    }
    b.strip(front, face, [wing(-1), top], [wing(1), top], facade, [0, 1]);
    for (const side of [1, -1]) b.strip(front, face, [wing(side), top], [wing(side), foot(side)], facade, [side, 0]);
    fan(b, inside, half, height, DARK, away);
    if (head) {
        // A staggered opening can span the gap between the ends of two different approach decks.
        const pavement = (p: Station, w: number) => b.at(p, [w, head.floor - p.z], paintOf(line, PAINT | BORE), 0, half);
        b.quad([pavement(front, -half), pavement(front, half), pavement(back, half), pavement(back, -half)], [0, 0, 1]);
        for (const side of [-1, 1]) b.strip(front, back, [side * half, -SINK_M], [side * half, height * SPRING], TILES, [-side, 0]);
        for (let k = 0; k < ARCH; k++) b.strip(front, back, arch[k], arch[k + 1], ARCH_LINING, [0, -1]);
    }
    // The box of the bore behind the facade: its walls and its roof. The bore runs on through it.
    const outer = (side: number) => side * Math.min(half + WALL_M, Math.abs(wing(side)));
    for (const side of [1, -1]) b.strip(face, back, [outer(side), foot(side)], [outer(side), top], body, [side, 0]);
    b.strip(face, back, [outer(-1), top], [outer(1), top], body, [0, 1]);
}

/** The bore from station s to t, `length` metres long, `half` metres wide on each side, seen from inside. */
function bore(b: MeshBuilder, s: Station, t: Station, line: Line, half: number, road: boolean, length: number, open?: number[], shared = false): void {
    const h = Math.max(line.h / 2, Math.min(line.h, half - ROAD_PORTAL.margin)), height = line.deck!, spring = SPRING * height, arch = outline(half, height);
    if (road) {
        const paint = paintOf(line, PAINT | BORE);
        b.quad([b.at(s, [-h, LIFT_M], paint, -h, h), b.at(s, [h, LIFT_M], paint, h, h), b.at(t, [h, LIFT_M], paint, h, h), b.at(t, [-h, LIFT_M], paint, -h, h)], b.outward(s, t, [0, 1]));
        for (const side of [1, -1]) if (!open?.includes(side)) {
            b.strip(s, t, [side * h, LIFT_M], [side * h, KERB_M], WALK, [-side, 0]);
            b.strip(s, t, [side * h, KERB_M], [side * half, KERB_M], WALK, [0, 1]);
        }
    } else if (line.code < RAIL_CODE) {
        // The unlit floor uses the same panel joints as a measured passage.
        const floor = (p: Station, x: number) => b.at(p, [x, LIFT_M], PASSAGE, x + half, 2 * half);
        b.quad([floor(s, half), floor(s, -half), floor(t, -half), floor(t, half)], b.outward(s, t, [0, 1]));
    } else {
        b.strip(s, t, [half, LIFT_M], [-half, LIFT_M], ROCK_FLOOR, [0, 1]);
    }
    // A track's bore is lined in concrete and dark.
    const track = line.code >= RAIL_CODE, wall = track ? LINING : road ? TILES : ROCK, vault = track ? LINING : road ? ARCH_LINING : ROCK;
    if (shared) return;
    for (const side of [1, -1]) if (!open?.includes(side)) b.strip(s, t, [side * half, 0], [side * half, spring], wall, [-side, 0]);
    for (let k = 0; k < ARCH; k++) b.strip(s, t, arch[k], arch[k + 1], vault, [-(arch[k][0] + arch[k + 1][0]), -(arch[k][1] + arch[k + 1][1] - 2 * spring)]);
    if (!road || track) return;
    // A lamp under the crown about every LAMPS_M.
    posts(s, t, length, (p, q) => b.quad([b.at(p, [-0.15, height - 0.05], LIGHT), b.at(p, [0.15, height - 0.05], LIGHT), b.at(q, [0.15, height - 0.05], LIGHT), b.at(q, [-0.15, height - 0.05], LIGHT)], b.outward(p, q, [0, -1])), LAMP_M, LAMPS_M);
}
