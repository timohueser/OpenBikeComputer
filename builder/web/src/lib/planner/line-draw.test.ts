import { describe, expect, it } from 'vitest';
import { lineFrom, lineTo, screenLine, shared, stretch } from './line-draw';
import type { Coordinate } from './map-types';

// One degree is 10 px on this screen.
const project = ([x, y]: Coordinate): [number, number] => [x * 10, y * 10];

describe('line draw', () => {
    it('keeps the points apart on screen, the last point, and their distances from the start of the route', () => {
        const line = screenLine([[0, 0], [0.1, 0], [1, 0], [1, 0.05]], project, 1.5, 20);
        expect(line).toEqual({ coordinates: [[0, 0], [1, 0], [1, 0.05]], along: [20, 30, 30.5] });
    });

    it('cuts a line at a distance along the route, between two of its points', () => {
        const line = screenLine([[0, 0], [1, 0], [1, 2]], project, 1.5, 100);
        expect(lineTo(line, 90)).toEqual([[0, 0]]);
        expect(lineTo(line, 115)).toEqual([[0, 0], [1, 0], [1, 0.5]]);
        expect(lineTo(line, 200)).toEqual([[0, 0], [1, 0], [1, 2]]);
        expect(lineFrom(line, 90)).toEqual([[0, 0], [1, 0], [1, 2]]);
        expect(lineFrom(line, 115)).toEqual([[1, 0.5], [1, 2]]);
        expect(lineFrom(line, 200)).toEqual([]);
    });

    it('counts the points that a line keeps from the line before it, at its start and at its end', () => {
        const before: Coordinate[] = [[0, 0], [1, 0], [2, 0], [3, 0]];
        // A new end, a new middle, the same line, and a line that only repeats: the end never counts a point twice.
        expect(shared(before, [[0, 0], [1, 0], [2, 0], [3, 0], [4, 0]])).toEqual([4, 0]);
        expect(shared(before, [[0, 0], [1, 0], [1.5, 1], [2, 0], [3, 0]])).toEqual([2, 2]);
        expect(shared(before, before)).toEqual([4, 0]);
        expect(shared([[0, 0], [0, 0]], [[0, 0], [0, 0], [0, 0]])).toEqual([2, 0]);
        expect(shared([], before)).toEqual([0, 0]);
    });

    it('finds the stretch of the route inside a view, with the point before it and the point after it', () => {
        const lines = [screenLine([[0, 0], [1, 0], [2, 0]], project, 1.5), screenLine([[2, 0], [3, 0], [4, 0], [5, 0]], project, 1.5, 20)];
        expect(stretch(lines, ([x]) => x >= 3 && x <= 4)).toEqual([20, 50]);
        expect(stretch(lines, ([x]) => x === 0)).toEqual([0, 10]);
        expect(stretch(lines, () => false)).toBeUndefined();
    });
});
