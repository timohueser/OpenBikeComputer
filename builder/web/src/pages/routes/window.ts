/** Which rows a long list draws. */

/** The height that the list takes for a row that it has not measured: the picture of a row, its padding and its line.
 * A row is never lower than its picture and its padding, so the rows that the list draws for a view fill it. */
export const ROW_PX = 105;

/** The rows that the list draws past each end of its view, so that a wheel step or Tab finds its row drawn. */
export const OVERSCAN = 5;

/** Where a list is scrolled to: a row in its view by key, and how far under the top of the view the row starts. A row
 * that the view cuts starts over it. */
export interface Place { key: string; top: number }

/** A drawn row, and the height of the rows between it and the drawn row before it, which the list does not draw. */
export interface Drawn { index: number; gap: number }

/**
 * The rows to draw of a list with these row `heights`, scrolled to `top`, with a view of the height `view`: the rows in
 * the view, `OVERSCAN` rows around them, the first and the last row, and the rows at `kept` that the list has. A `top`
 * past the end of the list counts as its end.
 */
export function drawnRows(heights: number[], top: number, view: number, kept: (number | undefined)[]): Drawn[] {
    const from = Math.max(0, Math.min(top, heights.reduce((sum, height) => sum + height, 0) - view));
    let first = 0, last = -1, at = 0;
    for (const height of heights) {
        if (at + height <= from) first++;
        if (at < from + view) last++;
        at += height;
    }
    const keep = new Set([0, heights.length - 1, ...kept]), rows: Drawn[] = [];
    let end = 0;
    at = 0;
    heights.forEach((height, index) => {
        if (keep.has(index) || (index >= first - OVERSCAN && index <= last + OVERSCAN)) {
            rows.push({ index, gap: at - end });
            end = at + height;
        }
        at += height;
    });
    return rows;
}
