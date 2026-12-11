import { describe, expect, it } from 'vitest';
import { drawnStretch, lineFrom, lineTo, screenLine, shared } from './line-draw';
import type { Coordinate } from './map-types';

// One degree is 10 px on this screen.
const project = ([x, y]: Coordinate): [number, number] => [x * 10, y * 10];
const line = (coordinates: Coordinate[], start = 0) => screenLine(coordinates, coordinates.map(project), 1.5, start);

describe('line draw', () => {
    it('keeps the points apart on screen, the last point, and their distances from the start of the route', () => {
        expect(line([[0, 0], [0.1, 0], [1, 0], [1, 0.05]], 20)).toEqual({ coordinates: [[0, 0], [1, 0], [1, 0.05]], along: [20, 30, 30.5] });
    });

    it('cuts a line at a distance along the route, between two of its points', () => {
        const cut = line([[0, 0], [1, 0], [1, 2]], 100);
        expect(lineTo(cut, 90)).toEqual([[0, 0]]);
        expect(lineTo(cut, 115)).toEqual([[0, 0], [1, 0], [1, 0.5]]);
        expect(lineTo(cut, 200)).toEqual([[0, 0], [1, 0], [1, 2]]);
        expect(lineFrom(cut, 90)).toEqual([[0, 0], [1, 0], [1, 2]]);
        expect(lineFrom(cut, 115)).toEqual([[1, 0.5], [1, 2]]);
        expect(lineFrom(cut, 200)).toEqual([]);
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

    describe('what a new route draws', () => {
        // Two segments along x, a point every 10 px, on a screen of 60 by 10 px: all of the route is in the view.
        const a: Coordinate[] = [[0, 0], [1, 0], [2, 0]], b: Coordinate[] = [[2, 0], [3, 0], [4, 0], [5, 0]];
        const draw = (segments: Coordinate[][], before: Coordinate[], width = 60) => drawnStretch(segments, before, project, 1.5, [width, 10]);

        it('draws a first route from its start to its end, and gives the lines of its segments', () => {
            expect(draw([a, b], [])).toEqual({ lines: [line(a), line(b, 20)], from: 0, to: 50 });
        });

        it('draws only the stretch that left the line before it', () => {
            // A new middle of the second segment, and a new end.
            expect(draw([a, [[2, 0], [3, 1], [4, 0], [5, 0]]], [...a, ...b])).toMatchObject({ from: 20, to: 20 + 2 * Math.hypot(10, 10) });
            expect(draw([a, [...b, [6, 0]]], [...a, ...b], 100)).toMatchObject({ from: 50, to: 60 });
        });

        it('draws nothing of the same line, nor of a line that only lost its end', () => {
            expect(draw([a, b], [...a, ...b])).toBeUndefined();
            expect(draw([a], [...a, ...b])).toBeUndefined();
        });

        it('draws the part of the new stretch that the view holds, from the point before it to the point after it', () => {
            // The view ends at 25 px: the point at 30 px is the point after it.
            expect(draw([a, b], [], 25)).toMatchObject({ from: 0, to: 30 });
            // The new end lies beyond the view, and so does a whole route.
            expect(draw([a, [...b, [6, 0], [7, 0]]], [...a, ...b], 25)).toBeUndefined();
            expect(drawnStretch([a, b], [], ([x, y]) => [x * 10 + 500, y * 10], 1.5, [60, 10])).toBeUndefined();
        });
    });
});
