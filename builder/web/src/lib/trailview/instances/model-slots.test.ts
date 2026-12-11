import { expect, it } from 'vitest';
import type { ModelSpec } from './instances';
import { phaseTable, residentSlots } from './model-slots';

it('keeps stable slots through repeated changes and recovers every model when the active set fits', () => {
    const catalogue: ModelSpec[] = Array.from({ length: 300 }, () => ({ tiers: [] }));
    const tier = { mesh: { vertices: new Uint8Array(48), index: new Uint16Array([0, 1, 2]) }, until: 20 };
    let slots = new Map<number, number>();
    for (const from of [0, 44, 0, 44]) {
        catalogue.forEach((spec, id) => {
            spec.tiers = id >= from ? [tier] : [];
            spec.priority = id >= 256 ? 1 : 3;
        });
        const next = residentSlots(catalogue, slots, 256);
        expect(next.size).toBe(256);
        expect(new Set(next.values()).size).toBe(256);
        const table = phaseTable(catalogue, next, 256);
        for (const [id, slot] of next) {
            expect((table[4 * Math.floor(id / 3) + 3] >>> (10 * (id % 3))) & 1023).toBe(slot + 1);
            if (slots.has(id)) expect(slot).toBe(slots.get(id));
        }
        expect(next.has(299)).toBe(true);
        expect(next.has(255)).toBe(from === 44);
        slots = next;
    }
});
