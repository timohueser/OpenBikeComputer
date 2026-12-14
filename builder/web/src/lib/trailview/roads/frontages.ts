import type { Build } from '../kinds/kind';
import { metresPerUnit, ROAD, RULES, type Shapes } from '../terrain/bins';
import { add, builtNear, gridOf, houseCover, near } from '../terrain/town';
import { stationAt } from '../structures/stations';
import { stationsIn, vergeClear, walkAt } from './cores';
import { classOf, sideOf } from './section';
import { TileMap } from '../stream/features';

export const LOCAL = new Set(['secondary', 'tertiary', 'residential', 'living_street', 'unclassified', 'pedestrian']);
const SPACING = 8, RADIUS = 2.6;
/** Model numbers reserved for candidates. Only the renderer has the regional ground pages to pick a model. */
export const STREET_KINDS = ['paving', 'border', 'planting', 'garden', 'centre'] as const;
export const PAVING = 0x10000 - STREET_KINDS.length, BORDER = PAVING + 1, PLANTING = PAVING + 2, GARDEN = PAVING + 3, CENTRE = PAVING + 4;

export interface Site { x: number; y: number; yaw: number; model: number; height?: number; tint?: number }
const cache = new TileMap<Shapes, Site[]>();

/** Sample both sides on the stroke's metre grid, including the tile buffer for agreement at cuts.
 * Keep gaps for entrances and reject a site when any of its three overlapping discs meets a way. */
function sites({ shapes, cores }: Pick<Build, 'shapes' | 'cores'>): Site[] {
    if (!shapes.buildings.length) return [];
    const { town } = cores, found: Site[] = [], grid = gridOf([]);
    for (const line of shapes.lines) {
        if (line.kind !== ROAD || line.gallery || line.roundabout || !LOCAL.has(classOf(line)) || line.z.length < 2) continue;
        const st = stationsIn(cores, line);
        if (st.length < 2) continue;
        const end = st.at(-1)!.along, offset = (line.stroke?.at ?? 0) * (line.stroke?.sign ?? 1);
        for (let d = Math.ceil((offset + 3) / SPACING) * SPACING - offset; d < end - 3; d += SPACING) {
            const s = stationAt(st, d), unit = metresPerUnit(s.y);
            if (Math.abs(stationAt(st, d - 2).z - stationAt(st, d + 2).z) > 0.32) continue;
            const cover = houseCover(town, s.x, s.y, unit, shapes.square, RULES.BUFFER_M / unit);
            if (cover < 0.245) continue;
            for (const side of [-1, 1] as const) {
                const { edge } = sideOf(line, side, s.v, s.h), a = (edge + 1.65) * side;
                let x = s.x + s.ax * a, y = s.y + s.ay * a;
                if (!builtNear(town, x, y, 22 / unit)) continue;
                // An independently mapped footway can take the place of the sidewalk.
                const walk = edge < s.h + 1 ? walkAt(cores, x, y) : undefined;
                if (walk) {
                    const { ax, ay } = walk.foot;
                    if (Math.abs(ax * s.ax + ay * s.ay) * unit ** 2 < 0.96) continue;
                    x = walk.foot.x + side * s.ax * (walk.edge + 1.65);
                    y = walk.foot.y + side * s.ay * (walk.edge + 1.65);
                }
                let busy = false;
                near(grid, x, y, x, y, 2 * RADIUS / unit, i => (busy ||= Math.hypot(found[i].x - x, found[i].y - y) * unit < 2 * RADIUS));
                if (busy) continue;
                found.push({ x, y, yaw: Math.atan2(-side * s.ax, -side * s.ay), model: CENTRE });
                add(grid, [x, y, x, y]);
            }
        }
    }
    return found;
}

export function townSites(out: Pick<Build, 'shapes' | 'cores'>) {
    return cache.get(out.shapes) ?? cache.set(out.shapes, sites(out)).get(out.shapes)!;
}

export function frontages(out: Pick<Build, 'shapes' | 'cores' | 'owns' | 'cornered' | 'taken'>): Site[] {
    return townSites(out).filter(({ x, y, yaw }) => {
        if (!out.owns(x, y)) return false;
        const unit = metresPerUnit(y);
        if (out.taken.some(([u, v, r]) => Math.hypot(u - x, v - y) * unit < RADIUS + r)) return false;
        return vergeClear(out.cores, x, y, yaw, out.cornered);
    });
}
