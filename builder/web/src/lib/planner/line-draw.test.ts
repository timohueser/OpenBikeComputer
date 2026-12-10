import { describe, expect, it } from 'vitest';
import { lineTo, screenLine } from './line-draw';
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
    });
});
