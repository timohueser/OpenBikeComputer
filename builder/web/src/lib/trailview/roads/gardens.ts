import type { Build } from '../kinds/kind';
import { TileMap, type Feature } from '../stream/features';
import { BLOCK, door, FARMHOUSE, fittedHomes, HOUSE } from '../structures/house-records';
import { linesNear, metresPerUnit, PATH, ringDistance, ROAD, RULES, type Node, type Shapes } from '../terrain/bins';
import { add, gridOf, houseCover, near } from '../terrain/town';
import { coreAt, vergeClear, waterNear } from './cores';
import { BORDER, GARDEN, LOCAL, PAVING, PLANTING, type Site } from './frontages';
import { classOf } from './section';

type Yard = Pick<Build, 'shapes' | 'cores' | 'owns' | 'cornered' | 'taken'>;
const cache = new TileMap<Shapes, Site[][]>();
const HOMES = new Set(['yes', 'house', 'detached', 'semidetached_house', 'residential', 'apartments', 'terrace', 'bungalow', 'farm']);

// The same window bay as facade() in houses.wgsl for styles with the standard window scale.
function offset(seed: number, kind: number, width: number) {
    const seeded = (b: number) => {
        let h = (Math.imul(seed, 747796405) + Math.imul(b, 2891336453)) >>> 0;
        h = Math.imul((h >>> ((h >>> 28) + 4)) ^ h, 277803737);
        return (((h >>> 22) ^ h) >>> 0) / 4294967296;
    };
    const spacing = kind === HOUSE ? 2.6 : kind === BLOCK ? 2.8 : 2.2;
    const n = Math.max(1, Math.floor(width / (spacing * (0.9 + 0.3 * seeded(19)))));
    const side = Math.floor(4 * seeded(20)), shift = n < 4 || kind === BLOCK ? 0 : side === 0 ? -1 : side === 3 ? 1 : 0;
    return width * ((Math.floor(n / 2) + 0.5 + shift) / n - 0.5);
}

function plots({ shapes, cores, cornered }: Yard, list: Feature[], tile: Node, town: Site[]) {
    const result: Site[][] = [], grid = gridOf([]);
    for (const { x, y } of town) add(grid, [x, y, x, y]);
    for (const { feature, building, front, fit, kind, seed, unit, x, y, template } of fittedHomes(list, tile)) {
        if (!template || !front || (kind > FARMHOUSE && kind !== BLOCK) || !HOMES.has(feature.tags.building ?? 'yes')) continue;
        const cover = houseCover(cores.town, x, y, unit, shapes.square, RULES.BUFFER_M / unit);
        if (cover < 0.035 || cover >= 0.245) continue;
        const angle = fit.angle + (fit.depth > fit.width ? Math.PI / 2 : 0);
        const wall = door(angle, front) - 1, yaw = angle + wall * Math.PI / 2;
        const length = Math.max(fit.width, fit.depth), breadth = Math.min(fit.width, fit.depth);
        const width = wall % 2 ? breadth : length, depth = wall % 2 ? length : breadth;
        if (width < 5 || width > 33 || depth > 30) continue;
        const u = offset(seed, kind, width), ax = Math.cos(yaw) / unit, ay = -Math.sin(yaw) / unit;
        const point = (side: number, out: number) => ({
            x: x + ax * (u + side) - ay * (depth / 2 + out),
            y: y + ay * (u + side) + ax * (depth / 2 + out),
        });
        // End at the first street or independent path in front of this door.
        const start = point(0, 0), mid = point(0, 7);
        const hit = coreAt(cores, start.x, start.y, 9) ?? coreAt(cores, mid.x, mid.y, 9);
        if (!hit || !(hit.line.kind === PATH || (hit.line.kind === ROAD && LOCAL.has(classOf(hit.line)))) || hit.line.roundabout) continue;
        const facing = hit.side * (ay * hit.foot.ax - ax * hit.foot.ay) * unit ** 2;
        if (facing < 0.89) continue;
        const metres = (((start.x - hit.foot.x) * hit.foot.ax + (start.y - hit.foot.y) * hit.foot.ay) * unit ** 2 * hit.side - hit.edge) / facing;
        if (metres < 2 || metres > 15) continue;
        const end = point(0, metres), half = point(0, metres / 2);
        let blocked = cornered(end.x, end.y);
        const crosses = (ring: number[]) => ringDistance(ring, start.x, start.y, end.x, end.y) * unit < 0.8;
        near(cores.town, start.x, start.y, end.x, end.y, 1 / unit, i => {
            if (i !== building && crosses(cores.town.rings[i])) blocked = true;
        });
        if (blocked || waterNear(cores, half.x, half.y, (metres / 2 + 1) / unit).some(r => r.some(crosses))) continue;
        const walk = [start.x, start.y, end.x, end.y];
        if (linesNear(shapes, half.x, half.y, (metres / 2 + cores.widest.half + 1) / unit).some(k => {
            const line = shapes.lines[k];
            if (line === hit.line) return false;
            for (let i = 0; i + 3 < line.xy.length; i += 2) {
                if (ringDistance(walk, line.xy[i], line.xy[i + 1], line.xy[i + 2], line.xy[i + 3]) * unit < line.h + 0.75) return true;
            }
            return false;
        })) continue;
        // Reserve the entrance and its wings as a group. A return must meet an accepted front edge.
        const tint = (n: number) => 0.75 + (n & 255) / 510;
        const path = { ...half, model: PAVING, height: metres, yaw };
        const items: Site[] = [];
        const busy = (p: { x: number; y: number }, r: number) => {
            let conflict = false;
            near(grid, p.x, p.y, p.x, p.y, r / unit, () => { conflict = true; });
            return conflict;
        };
        if (busy(half, 2.6) || busy(end, 2.6)) continue;
        const place = (side: number, out: number, turn: number, model: number) => {
            const p = point(side, out);
            if (busy(p, 4.8) || !vergeClear(cores, p.x, p.y, yaw + turn, cornered, model !== PLANTING)) return false;
            items.push({ ...p, yaw: yaw + turn, model, tint: tint(model === GARDEN ? seed : seed + Math.sign(side) * 23) });
            return true;
        };
        for (const side of [-1, 1]) {
            if (width / 2 - side * u < 3.9) continue;
            const edge = metres - 1.32;
            const wing = edge > 1.6 && place(side * 3.45, edge, 0, GARDEN);
            if (wing && edge >= 3.8) {
                const long = edge > 5.7;
                place(side * 5.5, edge - (long ? 2.35 : 1.6), side * Math.PI / 2, long ? GARDEN : BORDER);
            }
            if (edge > 5.4) place(side * 3, Math.min(4, edge / 2), 0, PLANTING);
            else if (edge > 2.7) place(side * 2.96, 1.25, 0, BORDER);
        }
        result.push([path, ...items]);
        add(grid, [Math.min(start.x, end.x), Math.min(start.y, end.y), Math.max(start.x, end.x), Math.max(start.y, end.y)]);
        for (const p of items) add(grid, [p.x, p.y, p.x, p.y]);
    }
    return result;
}

export function gardens(out: Yard, list: Feature[], tile: Node, town: Site[]) {
    const all = cache.get(out.shapes) ?? cache.set(out.shapes, plots(out, list, tile, town)).get(out.shapes)!;
    const kept: Site[] = [];
    for (const plot of all) {
        const walk = plot[0];
        if (!out.owns(walk.x, walk.y)) continue;
        const unit = metresPerUnit(walk.y);
        // Keep the entire walk free. A lamp beside a narrow hedge need only clear its actual footprint.
        const occupied = ({ x, y, yaw, model, height }: Site) => out.taken.some(([u, v, r]) => {
            const dx = (u - x) * unit, dy = (v - y) * unit;
            const along = Math.abs(dx * Math.cos(yaw) - dy * Math.sin(yaw));
            const across = dx * Math.sin(yaw) + dy * Math.cos(yaw);
            if (model === PAVING) return along < 0.75 + r && Math.abs(across) < height! / 2 + r;
            if (model === PLANTING) return Math.hypot(dx, dy) < 2 + r;
            return along < 2.45 + r && Math.abs(across) < 0.65 + r;
        });
        if (occupied(walk)) continue;
        kept.push(walk);
        for (let i = 1; i < plot.length; i++) {
            const plant = plot[i];
            if (!occupied(plant) && (plant.yaw === walk.yaw || kept.at(-1) === plot[i - 1])) kept.push(plant);
        }
    }
    return kept;
}
