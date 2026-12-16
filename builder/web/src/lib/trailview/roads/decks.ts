// The early bridge spans, their baked walks and the room each side leaves for a road that turns off.
import { BRIDGE, EDGE_BAND_M, isPath, junctionWays, metresPerUnit, PATH, PAVED_CODES, ringsBox, ROAD, vertexKey, walkOf, type Line } from '../terrain/bins';
import { deckMaterial } from '../structures/parts';
import { PARAPET_M } from '../structures/clearance';
import { LEFT, RIGHT } from '../terrain/town';
import { stationsOf, type Station } from '../structures/stations';
import { TileMap } from '../stream/features';

export { PARAPET_M };
/** A deck that leaves a road or a deck at a T starts at its edge, if its two ends together lose at most this share of its length. */
const TEE_SHARE = 0.5;
/** As `w.half < 2.0` of paved_look of looks.wgsl. */
const NARROW_M = 2;
/** A deck that runs on another deck's road within MEET_M of its height joins it there. */
const MEET_M = 1.0;
/** A road's core reaches this far past its carriageway, where it gives way or holds a deck's level. */
const CORE_M = 0.6;
/** A road that leaves a deck's end counts with its way out this far, and within SLACK_M past the deck's outer face. */
const LEAVES_M = 20, SLACK_M = 0.5;
/** A side gives way over at most this share of the deck, and this far past the leaving road's core. */
const GIVE_SHARE = 0.45, GIVE_CLEAR_M = 0.3;

/** The parapet sits on the outside of the slab's edge band. */
export const bandOf = (line: Line) => line.deckWalk ? EDGE_BAND_M : PARAPET_M;
export const deckHalf = (line: Line, side = LEFT | RIGHT) => line.h + ((line.deckWalk ?? 0) & side ? walkOf(line) : 0) + bandOf(line);

/** A paved road bridge at least NARROW_M wide, whose deck takes sidewalks and gives way (decksOf). */
export const isDeck = (line: Line) => line.kind === BRIDGE && !isPath(line) && PAVED_CODES.includes(line.code) && line.h >= NARROW_M;

/** A deck's plan. `walks`: its sidewalks' widths, left and right of its line. `yields`: at its start and at its end, the metres that its left and its right give to a road that leaves there. */
export interface DeckPlan {
    runs: [from: number, to: number, approach?: boolean][];
    material: ReturnType<typeof deckMaterial>;
    planned: boolean;
    walks: [number, number];
    yields: [[number, number], [number, number]];
}

const plans = new TileMap<Line[], Map<Line, DeckPlan>>();

/** The plans of a tile's decks, made once. */
export function decksOf(lines: Line[]): Map<Line, DeckPlan> {
    const known = plans.get(lines);
    if (known) return known;
    const plan = new Map<Line, DeckPlan>(), stationsFor = new Map<Line, Station[]>();
    const bridges = lines.filter(line => line.kind === BRIDGE);
    if (!bridges.length) return plan;
    const ways = junctionWays(lines);
    let tees: ReturnType<typeof teesOf> | undefined;
    const stations = (line: Line) => stationsFor.get(line) ?? stationsFor.set(line, stationsOf(line, () => line.h)).get(line)!;
    for (const line of bridges) {
        const material = deckMaterial(line), planned = isDeck(line);
        const list = stations(line), total = list[list.length - 1].along;
        const baked = deckRuns(line, total, planned && material.parapets && !!line.deckWalk);
        const runs = baked ?? [(tees ??= teesOf(lines))(line, total)];
        // Only a beam bridge has the parapets that a walk lies behind and that give way.
        if (!planned || !material.parapets) {
            plan.set(line, { runs, material, planned, walks: [0, 0], yields: [[0, 0], [0, 0]] });
            continue;
        }
        const walks: DeckPlan['walks'] = [0, 0], here = [0, line.z.length - 1].map(v => ways.get(vertexKey(line, v)) ?? []);
        if (line.deckWalk) {
            if (line.deckWalk & LEFT) walks[0] = walkOf(line);
            if (line.deckWalk & RIGHT) walks[1] = walkOf(line);
        }
        const outer = [deckHalf(line, LEFT), deckHalf(line, RIGHT)], frame = frameOf(list);
        const yields = here.map((at, end): [number, number] => {
            const out: [number, number] = [0, 0];
            // Where the deck itself starts at a road's edge, nothing stands to give way.
            if (!baked && (end ? runs[0][1] < total : runs[0][0] > 0)) return out;
            for (const { line: road, v, step, side } of at) {
                if (!side || road.kind !== ROAD) continue;
                const along = stations(road), from = along.findIndex(s => s.x === road.xy[2 * v] && s.y === road.xy[2 * v + 1]), core = road.h + CORE_M;
                for (let k = from; from >= 0 && k >= 0 && k < along.length && Math.abs(along[k].along - along[from].along) <= LEAVES_M; k += step) {
                    for (const a of [-core, 0, core]) {
                        const [metres, left] = frame(along[k].x + along[k].ax * a, along[k].y + along[k].ay * a), d = end ? total - metres : metres;
                        if (d <= 0 || d > GIVE_SHARE * total) continue;
                        if (left > line.h && left <= outer[0] + SLACK_M) out[0] = Math.max(out[0], d);
                        if (-left > line.h && -left <= outer[1] + SLACK_M) out[1] = Math.max(out[1], d);
                    }
                }
            }
            return out.map(d => (d > 0 ? Math.min(GIVE_SHARE * total, d + GIVE_CLEAR_M) : 0)) as [number, number];
        }) as DeckPlan['yields'];
        plan.set(line, { runs, material, planned, walks, yields });
    }
    plans.set(lines, plan);
    return plan;
}

/** A world point's metres along stations, and to their left. */
const frameOf = (list: Station[]) => (x: number, y: number): [number, number] => {
    let best: [number, number] = [0, 0], least = Infinity;
    for (let k = 0; k + 1 < list.length; k++) {
        const s = list[k], t = list[k + 1], unit = metresPerUnit(s.y), dx = (t.x - s.x) * unit, dy = (t.y - s.y) * unit, l2 = dx * dx + dy * dy || 1;
        const ex = (x - s.x) * unit, ey = (y - s.y) * unit, u = Math.max(0, Math.min(1, (ex * dx + ey * dy) / l2)), d = Math.hypot(ex - u * dx, ey - u * dy);
        if (d < least) [least, best] = [d, [s.along + u * (t.along - s.along), (ex * dy - ey * dx) / Math.sqrt(l2)]];
    }
    return best;
};

/** A pier needs a slab above it, including on a way split by a hidden stretch. */
export function supports(line: Line, plan: DeckPlan, x: number, y: number): boolean {
    const [at] = frameOf(stationsOf(line, () => line.h))(x, y);
    return plan.runs.some(([from, to, approach]) => !approach && from <= at && at <= to);
}

/** Levels run in rising stroke metres across tile cuts. Only a state change splits a run:
 * an A line can have D on both sides. A walked road keeps its kerbs on the open approaches. */
function deckRuns({ stroke, bridge }: Line, total: number, walked: boolean): DeckPlan['runs'] | undefined {
    if (!stroke || !bridge?.levels || bridge.tunnel === 'yes') return;
    const words = bridge.levels.split(' '), runs: DeckPlan['runs'] = [];
    if (words.length % 3 !== 1) return;
    const { at, sign } = stroke;
    let start = sign > 0 ? 0 : total, state = words[0];
    for (let i = 1; i <= words.length; i += 3) {
        if (state !== 'D' && state !== 'O' && state !== 'H') return;
        if (i < words.length && words[i + 1] !== 'A' && words[i + 1] !== 'C') return;
        const next = words[i + 2];
        if (state === next) continue;
        const end = i === words.length ? (sign > 0 ? total : 0) : Math.max(0, Math.min(total, (+words[i] - at) * sign));
        if (!Number.isFinite(end)) return;
        if (start !== end && (state === 'D' || (state === 'O' && walked))) {
            runs.push([Math.min(start, end), Math.max(start, end), state === 'O']);
        }
        start = end;
        state = next;
    }
    return runs;
}

/** Without baked levels, estimate the ends from through roads at T junctions. */
function teesOf(all: Line[]): (line: Line, total: number) => [number, number] {
    // Only keep widths where a bridge ends.
    const through = new Map<string, number>();
    for (const line of all) if (line.kind === BRIDGE) for (const v of [0, line.z.length - 1]) through.set(vertexKey(line, v), 0);
    for (const line of all) {
        const half = line.kind === BRIDGE ? deckHalf(line) : line.kind === ROAD || line.kind === PATH ? line.h : 0;
        for (let v = 1; half && v + 1 < line.z.length; v++) {
            const most = through.get(vertexKey(line, v));
            if (most !== undefined) through.set(vertexKey(line, v), Math.max(most, half));
        }
    }
    return (line: Line, total: number): [number, number] => {
        const cuts = [through.get(vertexKey(line, 0)) ?? 0, through.get(vertexKey(line, line.z.length - 1)) ?? 0];
        return cuts[0] + cuts[1] < TEE_SHARE * total ? [cuts[0], total - cuts[1]] : [0, total];
    };
}

/** The decks wider than `line` that it may run on: not those that it runs on into at a joint, and only those whose road comes within its box. */
export function wider(line: Line, lines: Line[]): Line[] {
    const joints = new Set([vertexKey(line, 0), vertexKey(line, line.z.length - 1)]), [x0, y0, x1, y1] = ringsBox([line.xy]);
    const unit = Math.min(metresPerUnit(y0), metresPerUnit(y1));
    return lines.filter(other => {
        if (other.kind !== BRIDGE || other.h <= line.h || joints.has(vertexKey(other, 0)) || joints.has(vertexKey(other, other.z.length - 1))) return false;
        const [a0, b0, a1, b1] = ringsBox([other.xy]), grow = other.h / unit;
        return a0 - grow <= x1 && a1 + grow >= x0 && b0 - grow <= y1 && b1 + grow >= y0;
    });
}

/** Whether a point of a deck lies on the road of one of the wider `decks` within MEET_M of its height. */
export function onDeck(s: { x: number; y: number; z: number }, decks: Line[]): boolean {
    const unit = metresPerUnit(s.y);
    for (const { xy, z, h } of decks) {
        for (let v = 0; v + 1 < z.length; v++) {
            const ax = xy[2 * v], ay = xy[2 * v + 1], dx = xy[2 * v + 2] - ax, dy = xy[2 * v + 3] - ay;
            const u = Math.min(1, Math.max(0, ((s.x - ax) * dx + (s.y - ay) * dy) / (dx * dx + dy * dy || 1)));
            if (Math.hypot(s.x - ax - u * dx, s.y - ay - u * dy) * unit <= h && Math.abs(s.z - z[v] - (z[v + 1] - z[v]) * u) < MEET_M) return true;
        }
    }
    return false;
}
