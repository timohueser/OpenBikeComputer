// Covered ways have a retaining wall on the hill side and open bays on a continuous sill on the valley side.
import PLAN from '../../../../../../data/trailview/plan.json' with { type: 'json' };
import { BRIDGE, junctionWays, metresPerUnit, ROAD, type JunctionWay, type Line } from '../terrain/bins';
import { INSIDE, MeshBuilder, mix, rgb, station, type Corner, type Station } from './mesh';
import type { Owns } from './node';

const CONCRETE = rgb('#b9b9b3'), LIP = rgb('#d1d1cb'), PLINTH = rgb('#838885'), ROOF = rgb('#797f74');
const WALL = rgb('#929896', INSIDE), SOFFIT = rgb('#777e80', INSIDE), REVEAL = rgb('#505957', INSIDE);

// At a narrower bridge (faces::taper), scale about the axis or, for a shared roof, the valley sill.
// The uphill wall follows the deck while the posts stay outside the path.
function frames(line: Line, joints: Iterable<JunctionWay[]>, outer: number, anchor: number) {
    const n = line.z.length, ends = [outer, outer];
    for (const pair of joints) {
        if (pair.length !== 2) continue;
        const here = pair.find(a => a.line === line), deck = pair.find(a => a.line.kind === BRIDGE);
        if (!here || !deck || deck.line.h >= line.h) continue;
        ends[here.v === 0 ? 0 : 1] = outer - (line.h - deck.line.h);
    }
    const along = [0];
    for (let v = 1; v < n; v++) {
        const i = v * 2, xy = line.xy;
        along.push(along[v - 1] + Math.hypot(xy[i] - xy[i - 2], xy[i + 1] - xy[i - 1]) * metresPerUnit(xy[i - 1]));
    }
    const total = along[n - 1], rate = PLAN.taper_rate;
    const cuts = [(outer - ends[0]) / rate, total - (outer - ends[1]) / rate];
    if (cuts[0] > cuts[1]) cuts.splice(0, 2, (cuts[0] + cuts[1]) / 2);
    return along.flatMap((d, v) => {
        const a = station(line, v);
        return [d, ...cuts.filter(x => x > d && x < along[v + 1])].map(x => {
            const s = x === d ? a : mix(a, station(line, v + 1), (x - d) / (along[v + 1] - d));
            const width = Math.min(outer, ends[0] + rate * x, ends[1] + rate * (total - x));
            const scale = (width + anchor) / (outer + anchor), shift = line.gallery! * anchor * (scale - 1);
            return { ...s, x: s.x + shift * s.ax, y: s.y + shift * s.ay, ax: s.ax * scale, ay: s.ay * scale, owner: v };
        });
    });
}

export function galleries(b: MeshBuilder, lines: Line[], owns: Owns): void {
    for (const line of lines) {
        if (!line.gallery || line.valley === 0 || !line.z.some((_, v) => v + 1 < line.z.length && owns(line.xy[2 * v], line.xy[2 * v + 1]))) continue;
        const side = line.gallery, road = line.kind === ROAD;
        const margin = road ? 0.4 : 0.2, thickness = road ? 0.65 : 0.45;
        const inner = line.h + margin, outer = inner + thickness;
        const front = Math.max(line.h, line.valley ?? 0) + margin, rim = front + thickness;
        const eave = rim + 0.4, back = outer + 1.5, roof = line.deck!, clear = roof - 1.2;
        const sill = road ? 0.95 : 0.65, chamfer = road ? 0.65 : 0.3;
        const c = (across: number, up: number): Corner => [side * across, up];
        const stations = frames(line, road ? junctionWays(lines).values() : [], outer, line.valley ? front : 0), n = stations.length;

        // A section facing along the way. Only the ends of the line need caps, never an internal node boundary.
        const cap = (s: Station, end: number, a: Corner, d: Corner, e: Corner, f: Corner, colour: number) => {
            const v = (p: Corner) => b.at(s, p, colour);
            b.quad([v(a), v(d), v(e), v(f)], [-end * s.ay, -end * s.ax, 0]);
        };
        for (let v = 0; v + 1 < n; v++) {
            const s = stations[v], t = stations[v + 1];
            if (!owns(line.xy[2 * s.owner], line.xy[2 * s.owner + 1])) continue;
            const length = Math.hypot(t.x - s.x, t.y - s.y) * metresPerUnit(s.y);
            if (!length) continue;
            // Each strip is a side of the solid in section. The slope drains over a projecting lip.
            const strip = (a: Corner, d: Corner, colour: number, across: number, up = 0) => b.strip(s, t, a, d, colour, [side * across, up]);
            strip(c(inner, -0.4), c(inner, sill), PLINTH, -1);
            strip(c(inner, sill), c(inner, clear - chamfer), WALL, -1);
            strip(c(inner, clear - chamfer), c(inner - chamfer, clear), REVEAL, -1, -1);
            strip(c(outer, -0.4), c(outer, clear), CONCRETE, 1);
            strip(c(inner - chamfer, clear), c(-eave, clear), SOFFIT, 0, -1);
            strip(c(outer, clear), c(back, clear), SOFFIT, 0, -1);
            strip(c(back, clear), c(back, roof), PLINTH, 1);
            strip(c(-eave, roof - 0.4), c(back, roof), ROOF, 0, 1);
            strip(c(-eave, clear), c(-eave, roof - 0.6), CONCRETE, -1);
            strip(c(-eave, roof - 0.6), c(-eave, roof - 0.4), LIP, -1);
            // The valley edge can project beyond the ground that carries the path.
            if (front > inner) {
                strip(c(0, -0.15), c(-front, -0.15), CONCRETE, 0, 1);
                strip(c(0, -0.4), c(-rim, -0.4), PLINTH, 0, -1);
            }
            strip(c(-front, -0.4), c(-front, sill), PLINTH, 1);
            strip(c(-rim, -0.4), c(-rim, sill), PLINTH, -1);
            strip(c(-front, sill), c(-rim, sill), LIP, 0, 1);
            for (const end of [-1, 1]) {
                if (end < 0 ? v !== 0 : v !== n - 2) continue;
                const p = end < 0 ? s : t;
                cap(p, end, c(-eave, clear), c(back, clear), c(back, roof - 0.2), c(-eave, roof - 0.6), CONCRETE);
                cap(p, end, c(-eave, roof - 0.6), c(back, roof - 0.2), c(back, roof), c(-eave, roof - 0.4), LIP);
                cap(p, end, c(inner, -0.4), c(outer, -0.4), c(outer, clear - chamfer), c(inner, clear - chamfer), CONCRETE);
                cap(p, end, c(inner, clear - chamfer), c(outer, clear - chamfer), c(outer, clear), c(inner - chamfer, clear), CONCRETE);
                if (front > inner) cap(p, end, c(0, -0.4), c(-front, -0.4), c(-front, -0.15), c(0, -0.15), PLINTH);
                cap(p, end, c(-front, -0.4), c(-rim, -0.4), c(-rim, sill), c(-front, sill), PLINTH);
            }
            // Divide each span into equal bays. A shared column has one owner even at a tile seam.
            const bays = Math.max(1, Math.round(length / (road ? 5 : 3)));
            const width = Math.min(road ? 0.8 : 0.5, length / (2 * bays));
            for (let k = 0; k < bays + Number(v === n - 2); k++) {
                const u = k / bays * (1 - width / length);
                const p = mix(s, t, u), q = mix(s, t, u + width / length);
                const foot = c(-front, sill), outside = c(-rim, sill), head = c(-front + chamfer, clear);
                const knee = c(-front, clear - chamfer), edge = c(-rim, clear);
                b.strip(p, q, outside, edge, CONCRETE, [-side, 0]);
                b.strip(p, q, foot, knee, WALL, [side, 0]);
                b.strip(p, q, knee, head, REVEAL, [side, -1]);
                for (const end of [-1, 1]) {
                    const st = end < 0 ? p : q;
                    cap(st, end, foot, outside, c(-rim, clear - chamfer), knee, CONCRETE);
                    cap(st, end, knee, c(-rim, clear - chamfer), edge, head, CONCRETE);
                }
            }
        }
    }
}
