import type { ModelSpec } from './instances';

/** The unused fourth word of each phase record holds three 10-bit slot numbers, plus one (zero means absent). */
export const IDS_PER_WORD = 3;

/**
 * Producers address a stable catalogue, including consecutive shapes of a plant or coats of a breed.
 * Only loaded models occupy draw slots. Choose by priority and catalogue order, independent of which
 * file arrived first. A model that stays keeps its slot and any baked impostor.
 */
export function residentSlots(catalogue: ModelSpec[], previous: Map<number, number>, capacity: number): Map<number, number> {
    const active = catalogue.flatMap((spec, id) => spec.tiers.length ? [id] : []);
    active.sort((a, b) => (catalogue[a].priority ?? 0) - (catalogue[b].priority ?? 0));
    const chosen = active.slice(0, capacity), used = new Set(chosen.map(id => previous.get(id)));
    let free = 0;
    return new Map(chosen.map(id => {
        while (used.has(free)) free++;
        return [id, previous.get(id) ?? free++];
    }));
}

/** Resolve the producer ids and each tree's phase and impostor references together. A missing phase
 * draws the summer crown until it fits. The map contains only slots with meshes in the GPU pools.
 */
export function phaseTable(catalogue: ModelSpec[], slots: Map<number, number>, capacity: number): Uint32Array<ArrayBuffer> {
    const words = new Uint32Array(capacity * 4);
    for (const [id, slot] of slots) {
        words[4 * Math.floor(id / IDS_PER_WORD) + 3] |= (slot + 1) << (10 * (id % IDS_PER_WORD));
        const spec = catalogue[id];
        spec.phases?.forEach(({ model, impostor = model }, phase) => {
            words[4 * slot] |= (slots.get(model) ?? slot) << (8 * phase);
            words[4 * slot + 1] = spec.tiers.length + 1;
            words[4 * slot + 2] |= (slots.get(impostor) ?? slot) << (8 * phase);
        });
    }
    return words;
}
