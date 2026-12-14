import { expect, it } from 'vitest';
import type { CatalogFacts, CatalogRecord } from '../../lib/planner/signed-routes';
import { collections, previews, ridge } from './collections';
import { defaultQuery, find, queryParams, readQuery, type Row } from './search';
import { effectiveQuery } from './slots';

function row(id: number, facts: Partial<CatalogFacts> = {}, record: Partial<CatalogRecord> = {}): Row {
    const stats = { length_m: 5000, ascent_m: 250, descent_m: 250 };
    return { ...stats, record: { ...stats, rank: 0, id, cells: [], kind: 'foot', loop: true, ...record },
        facts: { paved_pct: 0, big_road_pct: 0, water_pct: 0, ...facts }, ways: [{ kind: 'any', cost: 0 }],
        met: [], missed: [], unknown: [], shape: 'loop' };
}

const place = () => undefined;
const measured = { ridge_m: 1000, ridge_longest_m: 600 };

it('spreads preview cards across destinations without hiding longer options in the collection', () => {
    const walks = ['lake', 'lake', 'falls', 'peak'].map((objective, i) => row(i, { canopy_pct: 80 }, {
        made: { start: 'Station', access: 'n3', objective, relations: [1, 2], unknown: 10, graded: 90 },
    }));
    const forest = previews(collections(walks, place), 9)[0];
    expect(forest.cards.map(r => r.record.id)).toEqual([0, 2, 3]);
    expect(forest.rows).toEqual(walks);
});

it('requires total length, continuity and share on the original line, regardless of the return leg', () => {
    expect(ridge({ ...row(1, measured), shape: 'back', length_m: 10000 })).toBe(true);
    expect(ridge(row(2, { ...measured, ridge_m: 999 }, { length_m: 4000 }))).toBe(false);
    expect(ridge(row(3, { ...measured, ridge_longest_m: 599 }))).toBe(false);
    expect(ridge(row(4, measured, { length_m: 5001 }))).toBe(false);
    expect(ridge(row(5))).toBe(false);
});

it('ranks by wishes then open ridge metres, keeping unknown and wooded ridges and respecting an explicit sort', () => {
    const rows = [row(1, { ...measured, ridge_canopy_pct: 100 }), row(2, measured),
        row(3, { ...measured, ridge_canopy_pct: 0, canopy_pct: 70 }), row(4, { ...measured, ridge_canopy_pct: 90 })];
    rows[3].met = ['hut'];
    const ids = (sort: 'match' | 'length') => collections(rows, place, sort).find(group => group.id === 'ridge')!.rows.map(r => r.record.id);
    expect(ids('match')).toEqual([4, 3, 2, 1]);
    expect(ids('length')).toEqual([1, 2, 3, 4]);
});

it('counts only sustained T4–T6 on hikes, excluding MTB grades and results outside the search', () => {
    const grades_m = [0, 0, 3500, 200, 200, 100];
    const records = [row(1, {}, { grades_m }), row(2, {}, { grades_m, length_m: 5001 }), row(3, {}, { grades_m, kind: 'mtb' }),
        row(4, {}, { grades_m, ascent_m: 301 }), row(5, {}, { grades_m: [0, 0, 0, 499], length_m: 3000 })].map(r => r.record);
    const found = find({ ...defaultQuery('2026-07-01'), climb: [0, 300] }, { records, place, factsOf: place });
    expect(collections(found, place).find(group => group.id === 'alpine')?.rows.map(r => r.record.id)).toEqual([1]);
});

it('reserves scarce previews, excludes near duplicates and requires more than six distinct results', () => {
    const rows = Array.from({ length: 10 }, (_, i) => row(i, { water_pct: i < 4 ? 50 : 0, canopy_pct: i < 4 ? 85 : 0 },
        { hardest: [0, 4, 5].includes(i) ? 0 : 1 }));
    const groups = collections([...rows, { ...rows[0], shape: 'back' }], place);
    expect(previews(groups, 6)).toEqual([]);
    const shown = previews(groups, rows.length);
    expect(shown.map(group => [group.id, group.count, group.cards.map(r => r.record.id)])).toEqual([['water', 4, [1, 2, 3]], ['easy', 3, [0, 4, 5]]]);
    expect(shown[0].rows).toHaveLength(5);
});

it('keeps the activity and journey in a shared search without using hiking grades for rides', () => {
    const today = '2026-07-01', query = defaultQuery(today);
    query.activity = 'mtb';
    query.grade = [1, 3];
    query.lift = 'helps';
    const restored = readQuery(queryParams(query, today), today).query;
    expect(restored).toEqual(query);
    expect(effectiveQuery(restored, { from: false, way: false, trails: false }, today).grade).toEqual([0, 5]);
});
