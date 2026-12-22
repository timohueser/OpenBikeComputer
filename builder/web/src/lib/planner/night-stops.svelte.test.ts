import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { StopFinder, stretchKey } from './night-stops.svelte';
import { searchPlaces, type SearchContext } from './search/types';

vi.mock('./search/types', () => ({ searchPlaces: vi.fn() }));
const search = vi.mocked(searchPlaces);
const context = { plan: { coordinates: [], km: [], days: [], points: [] } } as unknown as SearchContext;
/** Past the rest of a stretch before its search. */
const settled = () => vi.advanceTimersByTimeAsync(300);

beforeEach(() => { vi.useFakeTimers(); });
afterEach(() => { vi.useRealTimers(); });

describe('StopFinder', () => {
    it('searches a failed stretch again on retry, and stops the search of a stretch no longer wanted', async () => {
        search.mockRejectedValue(new Error('offline'));
        const finder = new StopFinder(), first: [number, number] = [10, 30], second: [number, number] = [40, 60];
        finder.want('route', context, [first]);
        await settled();
        expect(finder.found[stretchKey('route', first)].state).toBe('error');

        search.mockReset().mockResolvedValue({ results: [] } as never);
        finder.retry(stretchKey('route', first));
        await settled();
        expect(finder.found[stretchKey('route', first)]).toEqual({ state: 'ready', stops: [] });

        search.mockReset().mockReturnValue(new Promise(() => {}));
        finder.want('route', context, [second]);
        await settled();
        const signal = search.mock.calls[0][3];
        finder.want('other', context, [first]);
        expect([signal.aborted, finder.found[stretchKey('route', second)], finder.found[stretchKey('route', first)]?.state]).toEqual([true, undefined, 'ready']);
    });

    it('searches the stretch that three quick edits end at, and none on the way', async () => {
        search.mockReset().mockResolvedValue({ results: [] } as never);
        const finder = new StopFinder(), edits: [number, number][] = [[10, 30], [12, 32], [14, 34]];
        for (const stretch of edits) {
            finder.want('route', context, [stretch]);
            await vi.advanceTimersByTimeAsync(100);
        }
        expect([finder.found[stretchKey('route', edits[2])].state, search.mock.calls.length]).toEqual(['loading', 0]);
        await settled();
        expect(search.mock.calls.map(call => call[4]!.where!.along!.from!.value)).toEqual([14]);
    });

    it('keeps only the places inside the stretch', async () => {
        const hotel = (along: number) => ({ source: `n${along}`, name: 'Hotel', kind: 'hotel', lon: 8, lat: 47, city: 'Town', region: '', distance: 0, precision: 'place', position: { along, distance: 0 } });
        search.mockReset().mockResolvedValue({ results: [hotel(5), hotel(20)] } as never);
        const finder = new StopFinder(), stretch: [number, number] = [10, 30];
        finder.want('route', context, [stretch]);
        await settled();
        const found = finder.found[stretchKey('route', stretch)];
        expect(found.state === 'ready' && found.stops.flatMap(stop => stop.sleep.map(p => p.km))).toEqual([20]);
    });

    it('keeps the same hotel on the returning night at its later kilometre and leaves an empty window empty', async () => {
        const hotel = (along: number) => ({ source: 'n70', name: 'Hotel View', kind: 'hotel', lon: .02, lat: 0, city: 'Town',
            region: '', distance: 0, precision: 'place', position: { along, distance: 0 } });
        const windows: [number, number][] = [[1, 3], [13, 14], [17, 19]];
        search.mockReset().mockResolvedValueOnce({ results: [hotel(2)] } as never)
            .mockResolvedValueOnce({ results: [] } as never).mockResolvedValueOnce({ results: [hotel(18)] } as never);
        const finder = new StopFinder();
        finder.want('return', context, windows);
        await settled();
        expect(windows.map(window => {
            const answer = finder.found[stretchKey('return', window)];
            return answer.state === 'ready' && answer.stops.flatMap(s => s.sleep.map(p => [p.place.id, p.km]));
        })).toEqual([[['n70', 2]], [], [['n70', 18]]]);
    });
});
