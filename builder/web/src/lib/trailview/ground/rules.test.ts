import { readdirSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { rulesOf, type Region, type Vocabulary } from '../rules/regions';
import { linear, mosaicsAt, packRulesOn, slots } from './rules';

const vocabulary: Vocabulary = {
    materials: [{ id: 'none', cover: 'grass', tags: ['rough'] }, { id: 'heath', cover: 'grass', tags: ['rough', 'moor'] }, { id: 'bracken', cover: 'grass' }],
    lithologies: [{ id: 'unknown', hardness: 0.5 }, { id: 'granite', hardness: 1 }],
};
const region: Region = {
    id: 'world', chain: ['world'], leaf: 'mixed', look: {
        snap: 0.4, hazeKm: 35, hazeHeight: 2500, mistTop: 0, softness: 0.08, gradient: 0.35, ramps: {}, outcrops: 0, turf_deg: 42,
        rock: '#8c877d', sea: { deep: '#2c5874', shallow: '#4f8088' }, grade: { shadow: [0, 0, 0], light: [0, 0, 0], saturation: 1 },
        materials: { bracken: { colour: { autumn: '#c86a1e' } } },
    },
    houses: [0, 0],
    trees: [], herds: [],
    ground: [], rows: {},
};

describe('the rules of the ground', () => {
    it('lays out the slots that look.wgsl reads', () => {
        const SLOT = slots(vocabulary);
        expect(SLOT.materials).toBe(33);
        expect(SLOT.traits).toBe(33 + 3);
        expect(SLOT.lithologies).toBe(33 + 6);
        expect([SLOT.patches, SLOT.terrain, SLOT.bedding, SLOT.snap, SLOT.sea, SLOT.shapes, SLOT.turf, SLOT.roads].map(slot => slot - SLOT.cliff)).toEqual([1, 3, 4, 5, 6, 8, 9, 10]);
        expect([SLOT.roadLine, SLOT.concrete, SLOT.setts, SLOT.zebra, SLOT.zebraSetts, SLOT.giveWay, SLOT.dashes, SLOT.kinds].map(slot => slot - SLOT.cliff)).toEqual([19, 20, 21, 22, 23, 24, 25, 26]);
        expect(SLOT.hardness).toBe(SLOT.kinds + 3);
        expect(SLOT.rows).toBe(SLOT.hardness + vocabulary.lithologies.length);
    });

    it('takes a region\'s marks from its rules, else those of the engine', () => {
        const SLOT = slots(vocabulary), at = (look: Region['look'], i: number) => Array.from(packRulesOn([{ ...region, look }], vocabulary, 318).subarray(4 * i, 4 * i + 4));
        const white = { ...region.look, zebra: '#ffffff', zebraSetts: '#808080', giveWay: { dash_m: 1, triangle: false }, dashes: { line: [4, 12] as [number, number], lane: [5, 15] as [number, number] } };
        expect(at(white, SLOT.zebra).slice(0, 3)).toEqual([1, 1, 1]);
        expect(at(white, SLOT.zebraSetts).slice(0, 3)).toEqual(linear('#808080').map(c => Math.fround(c)));
        expect(at(white, SLOT.giveWay).slice(0, 2)).toEqual([1, 0]);
        expect(at(white, SLOT.dashes)).toEqual([4, 12, 5, 15]);
        expect(at(region.look, SLOT.giveWay).slice(0, 2)).toEqual([0.5, 1]);
        expect(at(region.look, SLOT.dashes)).toEqual([3, 9, 6, 18]);
    });

    it('takes the concrete and the setts that a region names, else those of the engine', () => {
        const SLOT = slots(vocabulary), at = (look: Region['look'], i: number) => Array.from(packRulesOn([{ ...region, look }], vocabulary, 318).subarray(4 * i, 4 * i + 3));
        const named = { ...region.look, concrete: '#102030', setts: '#405060' };
        expect(at(named, SLOT.concrete)).toEqual(linear('#102030').map(c => Math.fround(c)));
        expect(at(named, SLOT.setts)).toEqual(linear('#405060').map(c => Math.fround(c)));
        expect(at(region.look, SLOT.concrete)).toEqual(linear('#9c9a97').map(c => Math.fround(c)));
    });

    it('fades in a paint that one season leaves out, at its own colour', () => {
        const SLOT = slots(vocabulary), slot = (data: Float32Array, i: number) => Array.from(data.subarray(4 * i, 4 * i + 4));
        // 15 November: autumn alone. Halfway to 15 February: half autumn, half winter.
        expect(mosaicsAt(318)).toEqual({ quarters: [3, 0], weight: 0 });
        expect(mosaicsAt(0).quarters).toEqual([3, 0]);
        const autumn = slot(packRulesOn([region], vocabulary, 318), SLOT.materials + 2), mid = slot(packRulesOn([region], vocabulary, 1), SLOT.materials + 2);
        expect(autumn.slice(0, 3)).toEqual(linear('#c86a1e').map(c => Math.fround(c)));
        expect(mid[3]).toBeCloseTo(1 - mosaicsAt(1).weight, 5);
        expect(mid.slice(0, 3)).toEqual(autumn.slice(0, 3));
    });

    it('paints the turf with the paint of the material that the region names, else not at all', () => {
        const SLOT = slots(vocabulary), turf = (look: Region['look']) => Array.from(packRulesOn([{ ...region, look }], vocabulary, 318).subarray(4 * SLOT.turf, 4 * SLOT.turf + 4));
        expect(turf({ ...region.look, turf: 'bracken' })).toEqual([...linear('#c86a1e').map(c => Math.fround(c)), 1]);
        expect(turf(region.look)[3]).toBe(0);
    });

    it('draws the dots before the blotches, whatever order the keys of rules.json have', () => {
        // rules.json sorts its keys (encoded of tools/trailview/rules.py), so fjell's heather comes before its scrub.
        const sorted = (v: unknown): unknown => (Array.isArray(v) ? v.map(sorted)
            : v && typeof v === 'object' ? Object.fromEntries(Object.keys(v).sort().map(k => [k, sorted((v as Record<string, unknown>)[k])])) : v);
        const read = (path: string) => JSON.parse(readFileSync(new URL(`../../../../../../data/trailview/${path}`, import.meta.url), 'utf8'));
        const regions = Object.fromEntries(readdirSync(new URL('../../../../../../data/trailview/regions', import.meta.url)).map(file => [file.replace(/\.json$/, ''), read(`regions/${file}`)]));
        const rules = rulesOf(sorted({ format: 3, materials: read('materials.json'), ids: [['fjell', '*'], ['world', '*']], regions }) as Parameters<typeof rulesOf>[0]);
        expect(Object.keys(rules.regions[0].look.patches ?? {})).toEqual(['heather', 'scrub']);
        const SLOT = slots(rules.vocabulary), data = packRulesOn(rules.regions, rules.vocabulary, 226);
        expect(Array.from(data.subarray(4 * SLOT.shapes, 4 * SLOT.shapes + 4))).toEqual([1.5, 1, 4, 0]);
    });

    it('lays the patches of a region over the materials that they name', () => {
        const SLOT = slots(vocabulary), patches: Region['look']['patches'] = {
            gone: null,
            scrub: { on: ['#rough'], colour: '#8a5a30', share: 0.2, size_m: 1.5, form: 'dots' },
            heather: { on: ['#moor'], colour: { summer: '#6a5232' }, share: 0.3, size_m: 4, form: 'blotches' },
        };
        const data = packRulesOn([{ ...region, look: { ...region.look, patches } }], vocabulary, 226), slot = (i: number) => Array.from(data.subarray(4 * i, 4 * i + 4));
        // Per material: its cover, the patches over it as bits, rocky, rough.
        expect([0, 1, 2].map(i => slot(SLOT.kinds + i))).toEqual([[2, 1, 0, 1], [2, 3, 0, 1], [2, 0, 0, 0]]);
        expect(slot(SLOT.patches + 1)).toEqual([...linear('#6a5232').map(c => Math.fround(c)), Math.fround(0.3)]);
        expect(slot(SLOT.shapes)).toEqual([1.5, 1, 4, 0]);
    });

    it("gives each material its clumps and stones, the region's where it names them", () => {
        const SLOT = slots(vocabulary), trait = (k: number) => (look: Region['look'], v = vocabulary) => packRulesOn([{ ...region, look }], v, 180)[4 * (SLOT.traits + 1) + k];
        const clumps = trait(1), stones = trait(3);
        expect([clumps(region.look), stones(region.look)]).toEqual([0, 0]);
        const rough = { ...vocabulary, materials: vocabulary.materials.map(m => (m.id === 'heath' ? { ...m, clumps: 0.75, stones: 0.5 } : m)) };
        expect([clumps(region.look, rough), stones(region.look, rough)]).toEqual([0.75, 0.5]);
        const named = { ...region.look, materials: { heath: { clumps: 0.25, stones: 0.125 } } };
        expect([clumps(named, rough), stones(named, rough)]).toEqual([0.25, 0.125]);
    });

    it('gives each lithology its hardness and the share of it that rough ground shows', () => {
        const lava = { ...vocabulary, lithologies: [...vocabulary.lithologies, { id: 'lava-flow', hardness: 0.75, shows: 0.5 }] }, SLOT = slots(lava);
        const packed = packRulesOn([region], lava, 180), at = (i: number) => Array.from(packed.slice(4 * (SLOT.hardness + i), 4 * (SLOT.hardness + i) + 2));
        expect([at(1), at(2)]).toEqual([[1, 0], [0.75, 0.5]]);
    });

    it("gives a material the region's share of the mosaic's own colour, none where it names none", () => {
        const SLOT = slots(vocabulary), mosaic = (look: Region['look']) => packRulesOn([{ ...region, look }], vocabulary, 180)[4 * (SLOT.mosaic + 1)];
        expect(mosaic(region.look)).toBe(0);
        expect(mosaic({ ...region.look, materials: { heath: { mosaic: 1 } } })).toBe(1);
    });
});
