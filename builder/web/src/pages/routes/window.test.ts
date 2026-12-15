import { expect, it } from 'vitest';
import { drawnRows, OVERSCAN } from './window';

const rows = (count: number, height = 100) => Array<number>(count).fill(height);
const indexes = (drawn: ReturnType<typeof drawnRows>) => drawn.rows.map(row => row.index);

it('draws the rows of the view and the overscan around them, and leaves the height of the others', () => {
    // The view shows 2,000 to 2,300 px: the rows 20 to 22.
    const drawn = drawnRows(rows(100), 2000, 300, []);
    expect(indexes(drawn)).toEqual(Array.from({ length: 3 + 2 * OVERSCAN }, (_, i) => 20 - OVERSCAN + i));
    expect(drawn.rows.map(row => row.gap)).toEqual([(20 - OVERSCAN) * 100, ...Array<number>(2 + 2 * OVERSCAN).fill(0)]);
    expect(drawn.tail).toBe((100 - 23 - OVERSCAN) * 100);
});

it('draws a row that the view only cuts', () => {
    expect(indexes(drawnRows(rows(100), 2050, 300, []))).toEqual(Array.from({ length: 4 + 2 * OVERSCAN }, (_, i) => 20 - OVERSCAN + i));
});

it('draws a short list whole, and the first rows before the view has a height', () => {
    expect(drawnRows(rows(3), 0, 800, [])).toEqual({ rows: [0, 1, 2].map(index => ({ index, gap: 0 })), tail: 0 });
    expect(drawnRows([], 0, 800, [])).toEqual({ rows: [], tail: 0 });
    expect(indexes(drawnRows(rows(100), 0, 0, []))).toEqual(Array.from({ length: OVERSCAN }, (_, i) => i));
});

it('keeps a row drawn outside the view, with the height of the rows between as its gap', () => {
    const drawn = drawnRows(rows(100), 2000, 300, [2, 90, 21, undefined, -1, 100]);
    expect(drawn.rows.filter(row => row.gap)).toEqual([{ index: 2, gap: 200 }, { index: 20 - OVERSCAN, gap: (20 - OVERSCAN - 3) * 100 }, { index: 90, gap: (90 - 23 - OVERSCAN) * 100 }]);
    expect(indexes(drawn)).toHaveLength(3 + 2 * OVERSCAN + 2);
    expect(drawn.tail).toBe(900);
});

it('reads the height of each row', () => {
    // 10 rows of 100 px, then rows of 50 px: the view from 1,000 px shows the rows 10 to 13.
    const drawn = drawnRows([...rows(10), ...rows(90, 50)], 1000, 200, []);
    expect(indexes(drawn)).toEqual(Array.from({ length: 4 + 2 * OVERSCAN }, (_, i) => 10 - OVERSCAN + i));
    expect(drawn.rows[0].gap).toBe((10 - OVERSCAN) * 100);
    expect(drawn.tail).toBe((100 - 14 - OVERSCAN) * 50);
});

it('takes a place past the end of the list as its end', () => {
    expect(indexes(drawnRows(rows(100), 50_000, 300, []))).toEqual(Array.from({ length: 3 + OVERSCAN }, (_, i) => 97 - OVERSCAN + i));
});
