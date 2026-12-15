import { expect, it } from 'vitest';
import { drawnRows, OVERSCAN } from './window';

const rows = (count: number, height = 100) => Array<number>(count).fill(height);
const indexes = (drawn: ReturnType<typeof drawnRows>) => drawn.map(row => row.index);
/** The rows `from` to `to`, and the first and the last of a list of 100. */
const around = (from: number, to: number) => [...new Set([0, ...Array.from({ length: to - from + 1 }, (_, i) => from + i), 99])];

it('draws the rows of the view, the overscan around them and the two ends, and leaves the height of the others', () => {
    // The view shows 2,000 to 2,300 px: the rows 20 to 22.
    const drawn = drawnRows(rows(100), 2000, 300, []);
    expect(indexes(drawn)).toEqual(around(20 - OVERSCAN, 22 + OVERSCAN));
    expect(drawn.filter(row => row.gap)).toEqual([{ index: 20 - OVERSCAN, gap: (20 - OVERSCAN - 1) * 100 }, { index: 99, gap: (99 - 23 - OVERSCAN) * 100 }]);
});

it('draws a row that the view only cuts', () => {
    expect(indexes(drawnRows(rows(100), 2050, 300, []))).toEqual(around(20 - OVERSCAN, 23 + OVERSCAN));
});

it('draws a short list whole, and the first rows before the view has a height', () => {
    expect(drawnRows(rows(3), 0, 800, [])).toEqual([0, 1, 2].map(index => ({ index, gap: 0 })));
    expect(drawnRows([], 0, 800, [])).toEqual([]);
    expect(indexes(drawnRows(rows(100), 0, 0, []))).toEqual(around(0, OVERSCAN - 1));
});

it('keeps a row drawn outside the view, with the height of the rows between as its gap', () => {
    const drawn = drawnRows(rows(100), 2000, 300, [2, 90, 21, undefined, -1, 100]);
    expect(drawn.filter(row => row.gap)).toEqual([{ index: 2, gap: 100 }, { index: 20 - OVERSCAN, gap: (20 - OVERSCAN - 3) * 100 },
        { index: 90, gap: (90 - 23 - OVERSCAN) * 100 }, { index: 99, gap: 800 }]);
    expect(drawn).toHaveLength(3 + 2 * OVERSCAN + 4);
});

it('reads the height of each row', () => {
    // 10 rows of 100 px, then rows of 50 px: the view from 1,000 px shows the rows 10 to 13.
    const drawn = drawnRows([...rows(10), ...rows(90, 50)], 1000, 200, []);
    expect(indexes(drawn)).toEqual(around(10 - OVERSCAN, 13 + OVERSCAN));
    expect(drawn.filter(row => row.gap)).toEqual([{ index: 10 - OVERSCAN, gap: (10 - OVERSCAN - 1) * 100 }, { index: 99, gap: (99 - 14 - OVERSCAN) * 50 }]);
});

it('takes a place past the end of the list as its end', () => {
    expect(indexes(drawnRows(rows(100), 50_000, 300, []))).toEqual(around(97 - OVERSCAN, 99));
});
