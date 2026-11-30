import { describe, expect, it } from 'vitest';
import type { TrailPart } from '../../lib/planner/signed-routes';
import { defaultStretch, loopStart, moveHandle, ridingOrder, heldStages, stageCount, stripCells } from './strip';

describe('stripCells', () => {
    it('makes each part as wide as its length, and a part with no length as wide as the mean', () => {
        // Two missing stages with no length at the start, then 10 km and 30 km, and a missing stage of 20 km.
        const parts: TrailPart[] = [
            { id: 1, stage: 1, end_m: 0, missing: true }, { id: 2, stage: 2, end_m: 0, missing: true },
            { id: 3, stage: 3, end_m: 10_000 }, { id: 4, stage: 4, end_m: 40_000 }, { id: 5, stage: 5, end_m: 60_000, missing: true },
        ];
        // The mean of 10, 30 and 20 km is 20 km, so the strip is 100 km wide.
        expect(stripCells(parts, true)).toEqual([
            { id: 1, share: 0.2, number: 1, missing: true, jump: false }, { id: 2, share: 0.2, number: 2, missing: true, jump: false },
            { id: 3, share: 0.1, number: 3, missing: false, jump: false }, { id: 4, share: 0.3, number: 4, missing: false, jump: false },
            { id: 5, share: 0.2, number: 5, missing: true, jump: false },
        ]);
        expect([stageCount(5, parts), stageCount(2, parts.slice(2, 4)), stageCount(3, parts.slice(0, 2)), stageCount(5), stageCount(1)])
            .toEqual(['2 of 5 stages', '2 stages', '3 stages, none listed', '5 stages', false]);
    });

    it('counts the stages of a trail by its stage count, also when one part stands for several stages', () => {
        // One official route stands for the stages 3 to 5 of a trail of six; another one for the stages 3 and 4 of four.
        const parts: TrailPart[] = [{ id: 1, stage: 1, end_m: 1 }, { id: 2, stage: 2, end_m: 2 }, { id: -1000000056100, stage: 3, end_m: 3 },
            { id: 6, stage: 6, end_m: 4 }];
        const missing = parts.map((part): TrailPart => part.id === 6 ? { ...part, missing: true } : part);
        expect([heldStages(parts, 6), stageCount(6, parts), stageCount(6, missing), stageCount(4, parts.slice(0, 3))])
            .toEqual([6, '6 stages', '5 of 6 stages', '4 stages']);
    });

    it('numbers no part of a trail with fewer than two stages, and marks a jump', () => {
        const sections: TrailPart[] = [{ id: -101, end_m: 50_000, cut: true }, { id: -102, end_m: 100_000, jump: true }];
        expect(stripCells(sections, false)).toEqual([
            { id: -101, share: 0.5, missing: false, jump: false }, { id: -102, share: 0.5, missing: false, jump: true },
        ]);
    });
});

describe('the selected stretch', () => {
    const parts: TrailPart[] = Array.from({ length: 80 }, (_, i) => ({ id: i + 1, stage: i + 1, length_m: 10, end_m: (i + 1) * 10 }));
    it('opens at the entering stage on a long trail, and takes the whole run when it fits', () => {
        expect(defaultStretch(parts, 10)).toEqual([9, 72]);
        expect(defaultStretch(parts, 78)).toEqual([77, 79]);
        expect(defaultStretch(parts.slice(0, 20), 10)).toEqual([0, 19]);
        expect(moveHandle(parts, [10, 10], 1, 79)).toEqual([10, 73]);
    });

    it('rotates a loop to the first section of the chosen stage in riding order', () => {
        const cut = [{ ...parts[0], cut: true as const }, { ...parts[1], stage: 1 }, parts[2]];
        expect(loopStart(cut, 1)).toBe(0);
        expect(loopStart(ridingOrder(cut, true), 2)).toBe(1);
    });

    it('snaps to held endpoints and keeps a jump between the same parts in reverse', () => {
        const run = parts.slice(0, 8).map((part, i) => ({ ...part, ...i === 4 && { missing: true as const }, ...i === 2 && { jump: true as const } }));
        expect(defaultStretch(run, 4)).toEqual([2, 7]);
        expect(moveHandle(run, [2, 7], 0, 0)).toEqual([2, 7]);
        expect(moveHandle(run, [2, 7], 1, 4)).toEqual([2, 3]);
        const back = ridingOrder(run, true);
        expect(back.map(p => p.id)).toEqual([8, 7, 6, 5, 4, 3, 2, 1]);
        expect(defaultStretch(back, 3)).toEqual([0, 5]);
        expect(ridingOrder(run, false, 2).map(p => p.id)).toEqual([3, 4, 5, 6, 7, 8, 1, 2]);
    });
});
