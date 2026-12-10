import { describe, expect, it } from 'vitest';
import { dayEnds, nightTowns } from './day-names';
import type { RoutePoint, Trip } from './editor';
import type { NightStops } from './night-stops.svelte';
import type { Proposal } from './stops';

const point = (id: string, kind: RoutePoint['kind'], label: string, locality?: string): RoutePoint => ({ id, kind, label, locality, coordinate: [8, 46] });
const trip = (loop = false): Trip => ({ days: 3, routeOrder: [], loop, points: [point('start', 'start', 'Meiringen'), ...loop ? [] : [point('finish', 'finish', 'Andermatt')]] });

describe('the names of the days', () => {
    it('names a night by its pinned place, else its suggestion, and keeps the last suggestion until its stops are found again', () => {
        let suggestions: Record<number, string> = { 2: 'Gadmen' };
        const found: Record<number, NightStops['state']> = {};
        const nights = {
            around: (night: number) => suggestions[night] ? { stop: { name: suggestions[night] } } as Proposal : undefined,
            found: (night: number) => found[night] ? { state: found[night] } as NightStops : undefined,
        };
        const days = [{ number: 1, pinned: point('night-1', 'night', 'Hotel Rössli', 'Innertkirchen') }, { number: 2, pinned: undefined }, { number: 3, pinned: undefined }];
        const kept = new Map<number, string>();
        expect(nightTowns(days, nights, kept)).toEqual(['Innertkirchen', 'Gadmen', undefined]);
        suggestions = {};
        found[2] = 'loading';
        expect(nightTowns(days, nights, kept)[1]).toBe('Gadmen');
        found[2] = 'ready';
        expect(nightTowns(days, nights, kept)[1]).toBeUndefined();
    });

    it('starts the first day and ends the last at the ends of the route, and names a night without a town by its number', () => {
        const ends = dayEnds(trip(), 3, ['Gadmen', undefined]);
        expect([1, 2, 3].map(ends)).toEqual([['Meiringen', 'Gadmen'], ['Gadmen', 'Night 2'], ['Night 2', 'Andermatt']]);
        expect(dayEnds(trip(true), 2, ['Gadmen'])(2)).toEqual(['Gadmen', 'Meiringen']);
    });
});
