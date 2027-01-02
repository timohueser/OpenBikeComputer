import { describe, expect, it } from 'vitest';
import type { RoutePoint } from './editor';
import type { Coordinate } from './geo';
import { routeNotes } from './route-notes';

describe('route notes', () => {
    it('merges the five kinds of note in route order', () => {
        const point: RoutePoint = { id: 'f', kind: 'finish', coordinate: [0.02, 0.002], label: 'f' };
        const notes = routeNotes(
            [{ point, coordinates: [[0.02, 0], [0.02, 0.002]], km: 0.22, at: 9 }],
            [{ coordinates: [], km: 0.5, at: 3 }],
            [{ closures: [{ kind: 'limited', condition: 'customers' }], coordinates: [], km: 0.3, at: 5 }],
            [{ coordinates: [], km: 2, at: 1, grade: 4 }, { coordinates: [], km: 1, at: 7, grade: 5 }],
            [{ coordinates: [], km: 2.7, at: 4, limit: 90 }],
        );
        expect(notes.map(note => [note.kind, note.km, note.length])).toEqual([['alpine', 1, 2], ['unrouted', 3, 0.5], ['mainroad', 4, 2.7], ['access', 5, 0.3], ['alpine', 7, 1], ['gap', 9, undefined]]);
        expect(notes.map(note => note.label)).toEqual(['Alpine path (T4)', 'No legal path', 'Main road, limit up to 90\u00a0km/h, no cycle lane mapped', 'Customers only', 'Alpine path (T5)', 'Ends 220 m before your point']);
    });

    it('joins a stretch to the last note of its kind and label that ends less than 2 km before it', () => {
        const point: RoutePoint = { id: 'f', kind: 'finish', coordinate: [0.3, 0.002], label: 'f' };
        const gap = (at: number) => ({ point, coordinates: [[0.3, 0], [0.3, 0.002]] as [Coordinate, Coordinate], km: 0.22, at });
        const closed = (kind: 'seasonal' | 'permit', at: number, km: number, coordinates: Coordinate[] = []) =>
            ({ closures: [{ kind, condition: kind === 'seasonal' ? 'nov-may' : '' }], coordinates, km, at });
        const first: Coordinate[] = [[0.1, 0], [0.11, 0]], second: Coordinate[] = [[0.13, 0], [0.135, 0]];
        const notes = routeNotes(
            [gap(20), gap(20.5)],
            [],
            [closed('seasonal', 10, 1, first), closed('permit', 11.2, 0.3), closed('seasonal', 12.9, 0.5, second), closed('seasonal', 15.5, 0.4)],
            [{ coordinates: [], km: 0.2, at: 11.5, grade: 4 }],
            [],
        );
        expect(notes.map(note => [note.kind, note.km, note.end !== undefined])).toEqual([
            ['access', 10, true], ['access', 11.2, false], ['alpine', 11.5, false], ['access', 15.5, false], ['gap', 20, false], ['gap', 20.5, false],
        ]);
        const [pass] = notes;
        expect(pass.label).toBe('May be closed Nov–May');
        expect(pass.end).toBeCloseTo(13.4);
        expect(pass.length).toBeCloseTo(1.5);
        expect(pass.coordinates).toEqual([first, second]);
    });

    it('joins alpine stretches of one grade, and keeps a row for each grade', () => {
        const alpine = (at: number, grade: number) => ({ coordinates: [], km: 0.5, at, grade });
        const notes = routeNotes([], [], [], [alpine(3, 4), alpine(4.5, 4), alpine(5.5, 5), alpine(6.5, 4)], []);
        expect(notes.map(note => [note.label, note.km, note.end, note.length])).toEqual([
            ['Alpine path (T4)', 3, 7, 1.5], ['Alpine path (T5)', 5.5, undefined, 0.5],
        ]);
    });
});
