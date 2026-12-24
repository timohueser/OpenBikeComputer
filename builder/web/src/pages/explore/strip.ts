/** The layout of the strip of stages on the trail card, one cell for each part of the trail in trail order, and its count. */
import { maxRidingDays } from '../../lib/planner/editor';
import type { TrailPart } from '../../lib/planner/signed-routes';

interface StripCell {
    id: number;
    /** The share of the width of the strip, from 0 to 1. */
    share: number;
    /** The official stage number, on a trail of two or more stages. */
    number?: number;
    missing: boolean;
    /** A clear gap before the cell. */
    jump: boolean;
}

/** A part is as wide as its length, the difference of its `end_m` to the part before. A part with no length is as wide
 * as the mean of the parts with one. */
export function stripCells(parts: TrailPart[], numbered: boolean): StripCell[] {
    const lengths = parts.map((part, i) => part.end_m - (parts[i - 1]?.end_m ?? 0));
    const known = lengths.filter(length => length > 0);
    const mean = known.length ? known.reduce((sum, length) => sum + length, 0) / known.length : 1;
    const widths = lengths.map(length => length > 0 ? length : mean), total = widths.reduce((sum, width) => sum + width, 0);
    return parts.map((part, i) => ({
        id: part.id, share: widths[i] / total, ...numbered && part.stage !== undefined ? { number: part.stage } : {},
        missing: !!part.missing, jump: !!part.jump,
    }));
}

export type Stretch = [first: number, last: number];

/** Reorder the parts, keeping each length and each gap on the same piece of trail. */
export function ridingOrder(parts: TrailPart[], reverse: boolean, first?: number): TrailPart[] {
    const from = first ?? (reverse ? parts.length - 1 : 0);
    let end = 0;
    return parts.map((_, i) => {
        const index = (from + (reverse ? -i : i) + parts.length) % parts.length;
        const part = parts[index];
        end += part.end_m - (parts[index - 1]?.end_m ?? 0);
        return { ...part, end_m: end, jump: (reverse ? parts[(index + 1) % parts.length].jump : part.jump) };
    });
}

/** A cut stage can occupy several cells. Rotate the circuit to its first held section in riding order. */
export function loopStart(parts: TrailPart[], at: number): number {
    const stage = parts[at].stage;
    if (stage === undefined) return at;
    let first = at;
    for (let i = at; i > 0 && !parts[i].jump && parts[i - 1].stage === stage; i--) {
        if (!parts[i - 1].missing) first = i - 1;
    }
    return first;
}

/** Selectable endpoints from a held part toward one end of its run, nearest first. */
function endpoints(parts: TrailPart[], from: number, step: 1 | -1): number[] {
    const ends: number[] = [];
    let days = 1;
    for (let i = from; i >= 0 && i < parts.length; i += step) {
        if (i !== from) {
            const before = parts[i - step];
            if ((step === 1 ? parts[i] : before).jump) break;
            if (parts[i].stage !== before.stage && ++days > maxRidingDays) break;
        }
        if (!parts[i].missing) ends.push(i);
    }
    return ends;
}

export function defaultStretch(parts: TrailPart[], opener?: number): Stretch | undefined {
    const first = parts.findIndex(p => !p.missing);
    if (first < 0) return undefined;
    const at = parts.findIndex(p => !p.missing && p.id === opener);
    let lo = at < 0 ? first : at;
    while (lo > 0 && !parts[lo].jump) lo--;
    while (parts[lo].missing) lo++;
    const hi = endpoints(parts, lo, 1).at(-1)!;
    let next = hi + 1;
    while (parts[next]?.missing && !parts[next].jump) next++;
    const start = at >= 0 && parts[next] && !parts[next].jump ? at : lo;
    return [start, endpoints(parts, start, 1).at(-1)!];
}

export function moveHandle(parts: TrailPart[], range: Stretch, side: 0 | 1, target: number): Stretch {
    const fixed = range[1 - side];
    const choices = endpoints(parts, fixed, side ? 1 : -1);
    const next = choices.reduce((best, i) => Math.abs(i - target) < Math.abs(best - target) ? i : best);
    return side ? [fixed, next] : [next, fixed];
}
