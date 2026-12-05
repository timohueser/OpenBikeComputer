import { describe, expect, it } from 'vitest';
import { CELL, DISC, FIRST_LEVEL, LINE, PER_LINE, groupPlaces, marksAt, opens, type Mark, type TilePlace } from './place-groups';
import { tileColumn, tileRow } from './place-index';
import { categoryIds, poiKinds, type PlaceCategory } from './poi-kinds';

const kinds = Object.keys(poiKinds);
const place = (id: number, kind: string, lon: number, lat: number, ele?: number): TilePlace =>
    ({ id, kind, category: poiKinds[kind].category, name: `${kind} ${id}`, lon, lat, ...ele !== undefined && { ele } });

/** Seeded places, most of them in a town of about 1 km. */
function town(count: number, seed: number, west = 8.262, south = 47.042): TilePlace[] {
    const random = () => (seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648;
    return Array.from({ length: count }, (_, i) => {
        const size = random() < .7 ? .012 : .11;
        const kind = kinds[Math.floor(random() * kinds.length)];
        return place(1000 + i * 7, kind, west + random() * size, south + random() * size, random() < .8 ? Math.round(random() * 3000) : undefined);
    });
}

const places = town(400, 7);
const quiet: PlaceCategory[] = categoryIds.filter(category => category !== 'water');
const discs = groupPlaces(places.filter(p => p.category === 'shop'), true), rows = groupPlaces(places.filter(p => quiet.includes(p.category)), false);
const zooms = Array.from({ length: 70 }, (_, i) => FIRST_LEVEL + i * .13);
const pixels = (mark: Mark, z: number) => [tileColumn(mark.lon, z) * 512, tileRow(mark.lat, z) * 512];
/** The centres of the icons of a row in pixels, as the row lays them out. */
const icons = (mark: Mark, z: number) => {
    const [x, y] = pixels(mark, z), count = mark.icons.length, lines = Math.ceil(count / PER_LINE);
    return mark.icons.map((_, i) => {
        const line = Math.floor(i / PER_LINE), across = Math.min(PER_LINE, count - line * PER_LINE);
        return [x + (i % PER_LINE - (across - 1) / 2) * CELL, y + (line - (lines - 1) / 2) * LINE];
    });
};
const ids = (marks: Mark[]) => marks.map(mark => mark.icons.flatMap(icon => icon.places.map(p => p.id)).sort((a, b) => a - b));

describe('place groups', () => {
    it('joins two discs at the zoom where they would touch, and not before', () => {
        // 25 px apart at zoom 14.3 on the equator.
        const apart = DISC * 360 / (512 * 2 ** 14.3), pair = [place(1, 'drinking_water', 0, 0), place(2, 'drinking_water', apart, 0)];
        const tree = groupPlaces(pair, true);
        expect(ids(marksAt(tree, 14.31))).toEqual([[1], [2]]);
        expect(ids(marksAt(tree, 14.29))).toEqual([[1, 2]]);
        expect(marksAt(tree, 12)).toEqual([expect.objectContaining({ key: 'd1', lon: 0, lat: 0 })]);
    });

    it('reaches further sideways with a row of more kinds', () => {
        // Two kinds on one point make a row of two icons; a third place 20 px right of the point or 20 px under it.
        const step = 20 * 360 / (512 * 2 ** 17), lat = -Math.atan(Math.sinh(20 * 2 * Math.PI / (512 * 2 ** 17))) * 180 / Math.PI;
        const rows = (lon: number, lat: number) => ids(marksAt(groupPlaces([place(1, 'viewpoint', 0, 0), place(2, 'cafe', 0, 0), place(3, 'toilets', lon, lat)], false), 17));
        expect(rows(step, 0)).toEqual([[1, 2, 3]]);
        expect(rows(0, lat)).toEqual([[1, 2], [3]]);
    });

    it('keeps the marks of every zoom apart', () => {
        for (const z of zooms) {
            const centres = marksAt(discs, z).map(mark => pixels(mark, z));
            const close = centres.flatMap((a, i) => centres.slice(i + 1).filter(b => Math.hypot(a[0] - b[0], a[1] - b[1]) < DISC - 1e-6));
            expect(centres.length).toBeGreaterThan(1);
            expect(close).toEqual([]);
        }
        for (const z of zooms.filter(z => z >= 16)) {
            const cells = marksAt(rows, z).map(mark => icons(mark, z));
            const close = cells.flatMap((a, i) => cells.slice(i + 1).filter(b => a.some(p => b.some(q => Math.hypot(p[0] - q[0], p[1] - q[1]) < CELL - 1e-6))));
            expect(close).toEqual([]);
        }
        expect(marksAt(rows, 16).some(mark => mark.icons.length > 1)).toBe(true);
    });

    it('only splits marks when the zoom grows', () => {
        for (const [index, z] of zooms.slice(1).entries()) {
            const below = marksAt(discs, zooms[index]), counted = new Set(below.flatMap(mark => mark.icons[0].places));
            for (const mark of marksAt(discs, z)) {
                const kept = mark.icons[0].places.filter(p => counted.has(p));
                if (kept.length) expect(below.filter(other => kept.some(p => other.icons[0].places.includes(p)))).toHaveLength(1);
            }
        }
    });

    it('gives the same groups for the same places in another order', () => {
        expect(groupPlaces([...places].reverse(), false)).toEqual(groupPlaces(places, false));
    });

    it('shows the highest summit and the highest pass of a square first', () => {
        // The middle of the zoom-16 tile 16/34272/23013, so the places share each square of zoom 13 to 16.
        const lon = (34272.5 / 2 ** 16) * 360 - 180, lat = Math.atan(Math.sinh(Math.PI * (1 - 2 * 23013.5 / 2 ** 16))) * 180 / Math.PI;
        const shown = (places: TilePlace[], z: number) => ids(marksAt(groupPlaces(places, true), z)).flat().sort((a, b) => a - b);
        const peaks = [place(1, 'summit', lon, lat, 1000), place(2, 'summit', lon, lat), place(7, 'summit', lon, lat, 1000), place(9, 'pass', lon, lat, 900)];
        for (const z of [12, 15.9]) expect(shown(peaks, z)).toEqual([1, 9]);
        expect(shown(peaks, 16)).toEqual([1, 2, 7, 9]);
        // The next zoom-16 tile to the east shares its square of zoom 15 with the peaks above.
        const east = [...peaks, place(11, 'summit', lon + 360 / 2 ** 16, lat, 500)];
        expect(shown(east, 14)).toEqual([1, 9]);
        expect(shown(east, 15)).toEqual([1, 9, 11]);
        expect(shown([...peaks, place(5, 'summit', lon, lat, 2000)], 12)).toEqual([5, 9]);
    });

    it('keeps the key and the position of a group when a peak appears', () => {
        const tree = groupPlaces([place(1, 'summit', 8.3, 47.05, 100), place(2, 'summit', 8.3, 47.05, 900)], true);
        expect(ids(marksAt(tree, 15.9))).toEqual([[2]]);
        expect(ids(marksAt(tree, 16))).toEqual([[1, 2]]);
        for (const z of [12, 16, 22]) expect(marksAt(tree, z)).toEqual([expect.objectContaining({ key: 'd2', lon: 8.3, lat: 47.05 })]);
    });
});

describe('place marks', () => {
    it('gives rows from level 16, with one icon for each kind of the group in the order of the kinds', () => {
        expect(marksAt(rows, 15.99)).toEqual([]);
        for (const z of [16, 17.4, 20]) {
            for (const mark of marksAt(rows, z)) {
                const shown = mark.icons.map(icon => icon.category);
                expect(mark.disc).toBe(false);
                expect(shown).toEqual(categoryIds.filter(category => shown.includes(category)));
                expect(shown.every(kind => quiet.includes(kind))).toBe(true);
                for (const icon of mark.icons) expect(icon.places.length && icon.places.every(p => p.category === icon.category)).toBe(true);
            }
        }
    });

    it('opens one place, lists up to eight, and zooms to more below level 17', () => {
        const some = (count: number) => places.slice(0, count);
        expect(opens(some(1), 12)).toBe('place');
        expect(opens(some(8), 12)).toBe('list');
        expect(opens(some(9), 16)).toBe('zoom');
        expect(opens(some(9), 17)).toBe('list');
    });
});
