import { describe, expect, it } from 'vitest';
import { CELL, DISC, FIRST_LEVEL, LINE, PER_LINE, covered, groupPlaces, marksAt, opens, type Mark, type TilePlace, type Tree } from './place-groups';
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
/** The point `x` px east and `y` px south of the point 0° 0° at zoom `z`. */
const offset = (x: number, y: number, z: number): [number, number] =>
    [x * 360 / (512 * 2 ** z), -Math.atan(Math.sinh(y * 2 * Math.PI / (512 * 2 ** z))) * 180 / Math.PI];
/** Just above each zoom where a join starts, and each level: the marks of a tree lie closest there. */
const edges = (tree: Tree) => [...new Set(tree.below.filter((_, index) => tree.joins[index] >= 0))].map(z => z + 1e-9)
    .concat(Array.from({ length: 10 }, (_, i) => FIRST_LEVEL + i));

describe('place groups', () => {
    it('joins two discs at the zoom where they would touch, and not before', () => {
        // A disc apart at zoom 14.3.
        const tree = groupPlaces([place(1, 'drinking_water', 0, 0), place(2, 'drinking_water', ...offset(DISC, 0, 14.3))], true);
        expect(ids(marksAt(tree, 14.31))).toEqual([[1], [2]]);
        expect(ids(marksAt(tree, 14.29))).toEqual([[1, 2]]);
        expect(marksAt(tree, 12)).toEqual([expect.objectContaining({ key: 'd1', lon: 0, lat: 0 })]);
    });

    it('reaches further sideways with a row of more kinds', () => {
        // Two kinds on one point make a row of two marks; a third place 1.25 cells right of the point or under it.
        const rows = ([lon, lat]: number[]) => ids(marksAt(groupPlaces([place(1, 'viewpoint', 0, 0), place(2, 'cafe', 0, 0), place(3, 'toilets', lon, lat)], false), 17));
        expect(rows(offset(1.25 * CELL, 0, 17))).toEqual([[1, 2, 3]]);
        expect(rows(offset(0, 1.25 * CELL, 17))).toEqual([[1, 2], [3]]);
    });

    it('joins a row by the icons it has at that zoom', () => {
        // A row of two marks at ± half a cell gets its third kind at zoom 17, and its marks move to -1, 0 and 1 cell. The
        // supermarket under the mark at half a cell would touch the row of two at zoom 16.59, and touches the row of three
        // at 16.41.
        const tree = groupPlaces([place(1, 'viewpoint', 0, 0), place(2, 'cafe', 0, 0), place(3, 'toilets', ...offset(1.5 * CELL, 0, 17)),
            place(4, 'supermarket', ...offset(CELL / 2, 15 / 16 * CELL, 16.5))], false);
        expect(ids(marksAt(tree, 16.5))).toEqual([[1, 2, 3], [4]]);
        expect(ids(marksAt(tree, 16.4))).toEqual([[1, 2, 3, 4]]);
        // A viewpoint gets a café a cell to its right at zoom 17, and its row grows to the left too. The toilets 1.25 cells
        // to its left would touch that row from zoom 17.26, but the row starts at 17.
        const grown = groupPlaces([place(1, 'viewpoint', 0, 0), place(2, 'cafe', ...offset(CELL, 0, 17)), place(3, 'toilets', ...offset(-1.25 * CELL, 0, 17))], false);
        expect(ids(marksAt(grown, 17.1))).toEqual([[1], [2], [3]]);
        expect(ids(marksAt(grown, 16.9))).toEqual([[1, 2, 3]]);
    });

    it('reaches further with the count badge of a disc, up and to the right', () => {
        // Two places on one point make a disc with a badge; a third place 1.2 discs from that point at zoom 15.
        const discs = ([lon, lat]: number[]) => ids(marksAt(groupPlaces([1, 2].map(id => place(id, 'drinking_water', 0, 0)).concat(place(3, 'drinking_water', lon, lat)), true), 15));
        const far = 1.2 * DISC / Math.SQRT2;
        expect(discs(offset(far, -far, 15))).toEqual([[1, 2, 3]]);
        expect(discs(offset(-far, far, 15))).toEqual([[1, 2], [3]]);
    });

    it('keeps the marks of every zoom apart', () => {
        for (const z of edges(discs)) {
            const centres = marksAt(discs, z).map(mark => pixels(mark, z));
            const close = centres.flatMap((a, i) => centres.slice(i + 1).filter(b => Math.hypot(a[0] - b[0], a[1] - b[1]) < DISC - 1e-6));
            expect(centres.length).toBeGreaterThan(1);
            expect(close).toEqual([]);
        }
        for (const z of edges(rows).filter(z => z >= 16)) {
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

    it('finds the icons of a row that a disc covers at a zoom and that come clear of it by the highest zoom', () => {
        // A row of water and a restaurant, and a shop 12 px beside the restaurant, the second icon of the row, at zoom 16.
        const row = marksAt(groupPlaces([place(1, 'drinking_water', 0, 0), place(2, 'restaurant', 0, 0)], false), 16);
        const disc = (x: number) => marksAt(groupPlaces([place(3, 'supermarket', ...offset(x, 0, 16))], true), 16);
        expect(row[0].icons.map(icon => icon.category)).toEqual(['water', 'food']);
        expect([...covered([...row, ...disc(CELL / 2 + 12)], 16, 18)]).toEqual(['r1/1']);
        // The edge of the disc at the centre of the icon covers nothing, and one zoom in the marks lie apart.
        expect(covered([...row, ...disc(CELL / 2 + DISC / 2)], 16, 18).size).toBe(0);
        expect(covered([...row, ...disc(CELL / 2 + 12)], 17, 18).size).toBe(0);
        expect(covered(row, 16, 18).size).toBe(0);
        // A disc so near the row that it still covers the icon at the highest zoom: the icon stays, at every zoom.
        for (const zoom of [16, 17, 18]) expect(covered([...row, ...disc(CELL / 8)], zoom, 18).size).toBe(0);
        expect(covered([...row, ...disc(CELL / 2 + 12)], 16, 16).size).toBe(0);
    });

    it('opens one place, lists up to eight, and zooms to more below level 17', () => {
        const some = (count: number) => places.slice(0, count);
        expect(opens(some(1), 12)).toBe('place');
        expect(opens(some(8), 12)).toBe('list');
        expect(opens(some(9), 16)).toBe('zoom');
        expect(opens(some(9), 17)).toBe('list');
    });
});
