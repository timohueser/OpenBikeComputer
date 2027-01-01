import { afterEach, describe, expect, it, vi } from 'vitest';
import type { PlannerConfig } from '../../planner/config';
import type { Source } from '../../planner/layers/archive';
import { BUDGETS } from '../budget';
import { GroundSource } from './ground';

const opens = vi.hoisted(() => new Map<string, () => Promise<unknown>>());
vi.mock('../../planner/layers/archive', async original => ({ ...(await original<object>()), openSource: (url: string) => opens.get(url)!() }));
vi.mock('../../planner/release', () => ({ releaseFetch: async () => ({ ok: true, json: async () => ({}) }) }));
vi.mock('../rules/regions', () => ({ rulesOf: () => ({ regions: [] }) }));

// Workers that build no pages.
class FakeWorker {
    onmessage?: (event: { data: unknown }) => void;
    postMessage({ id }: { id: number }) {
        queueMicrotask(() => this.onmessage!({ data: { id, pages: [], complete: true } }));
    }
}

const source = (get = vi.fn(async () => new Uint8Array(1)), metadata = {}) =>
    ({ metadata, minZoom: 0, maxZoom: 12, bounds: [-180, -85, 180, 85], get }) as unknown as Source;

async function ground(snow?: () => Promise<unknown>) {
    vi.stubGlobal('Worker', FakeWorker);
    opens.clear();
    opens.set('ground', async () => source(undefined, { trailview_format: 3 }));
    const layers: Record<string, string> = { 'trailview-ground': 'ground' };
    if (snow) {
        layers.snow = 'snow';
        opens.set('snow', snow);
    }
    const opened = (await GroundSource.open({ trailview_rules: 'rules', layers } as unknown as PlannerConfig, BUDGETS.desktop.caps))!;
    return (z = 5, x = 3, y = 4, band = 10) => opened.pages(z, x, y, [0, 1], { weight: 0, band }, 0);
}

describe('the snow of the ground', () => {
    afterEach(() => (vi.unstubAllGlobals(), vi.restoreAllMocks()));

    it('opens only the dates in use and reports their credits as soon as they open', async () => {
        vi.stubGlobal('Worker', FakeWorker);
        opens.clear();
        opens.set('ground', async () => source(undefined, { trailview_format: 3 }));
        const layers: Record<string, string> = { 'trailview-ground': 'ground' };
        for (const q of ['q1', 'q2', 'q3', 'q4']) {
            layers['trailview-colour-' + q] = q;
            opens.set(q, vi.fn(async () => source(undefined, { trailview_format: 2, attribution: q })));
        }
        const view = (await GroundSource.open({ trailview_rules: 'rules', layers } as unknown as PlannerConfig, BUDGETS.desktop.caps))!;
        expect(view.attribution).toEqual(['q1']);
        const changed = view.onAttribution = vi.fn();
        const pages = (q: [number, number]) => view.pages(5, 3, 4, q, { weight: 0, band: 10 }, 0);
        const loaded = await Promise.all([pages([2, 3]), pages([2, 3])]);
        expect(loaded.every(p => p.complete)).toBe(true);
        expect(opens.get('q2')).not.toHaveBeenCalled();
        expect(opens.get('q3')).toHaveBeenCalledTimes(1);
        expect(changed).toHaveBeenCalledTimes(2);
        await pages([0, 1]);
        expect(view.attribution.sort()).toEqual(['q1', 'q2', 'q3', 'q4']);
    });

    it('reads the snow tile of a ground tile once for dates in different bands', async () => {
        const get = vi.fn(async () => new Uint8Array(512 * 512));
        const pages = await ground(async () => source(get, { snow_format: 1 }));
        expect((await pages(5, 3, 4, 22)).complete).toBe(true);
        expect((await pages(5, 3, 4, 38)).complete).toBe(true);
        expect(get).toHaveBeenCalledTimes(1);
    });

    it('leaves out a snow archive that is not open, without a wait, and opens it again once after the wait of its failure', async () => {
        vi.spyOn(console, 'warn').mockImplementation(() => {});
        const get = vi.fn(async () => new Uint8Array(512 * 512));
        let open!: (archive: Source) => void;
        const snow = vi.fn()
            .mockRejectedValueOnce(new Error('timeout'))
            .mockReturnValueOnce(new Promise(resolve => (open = resolve)));
        const pages = await ground(snow);
        expect((await pages()).complete).toBe(false);
        expect(snow).toHaveBeenCalledTimes(1);
        const start = Date.now();
        vi.spyOn(Date, 'now').mockImplementation(() => start + 60_000);
        expect((await pages()).complete).toBe(false);
        expect((await pages()).complete).toBe(false);
        open(source(get, { snow_format: 1 }));
        await new Promise(resolve => setTimeout(resolve));
        expect((await pages()).complete).toBe(true);
        expect([snow.mock.calls.length, get.mock.calls.length]).toEqual([2, 1]);
    });

    it('leaves out a snow archive of another format, and the pages are complete', async () => {
        const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
        const get = vi.fn(async () => new Uint8Array(512 * 512));
        const snow = vi.fn(async () => source(get, { snow_format: 2 }));
        const pages = await ground(snow);
        expect((await pages()).complete).toBe(true);
        expect((await pages()).complete).toBe(true);
        expect([snow.mock.calls.length, get.mock.calls.length, warn.mock.calls.length]).toEqual([1, 0, 1]);
    });

    it('reads the nearest ancestor of a missing snow tile down to zoom 7', async () => {
        const get = vi.fn(async (z: number) => (z === 7 ? new Uint8Array(512 * 512) : undefined));
        const pages = await ground(async () => source(get as unknown as Parameters<typeof source>[0], { snow_format: 1 }));
        expect((await pages(10, 600, 400)).complete).toBe(true);
        expect(get.mock.calls.map(([z]) => z)).toEqual([10, 9, 8, 7]);
    });

});

describe('the ground workers', () => {
    afterEach(() => vi.unstubAllGlobals());

    it('give the tiles that read one colour tile to one worker each time, and those of the next colour tile to the other', async () => {
        const jobs: number[] = [];
        let started = 0;
        vi.stubGlobal('Worker', class extends FakeWorker {
            private readonly index = started++;
            postMessage(message: { id: number; job?: unknown }) {
                if (message.job) jobs.push(this.index);
                super.postMessage(message);
            }
        });
        opens.clear();
        opens.set('ground', async () => source(undefined, { trailview_format: 3 }));
        const layers: Record<string, string> = { 'trailview-ground': 'ground', 'trailview-colour-q1': 'colour', 'trailview-colour-q2': 'colour' };
        opens.set('colour', async () => ({ ...source(undefined, { trailview_format: 2 }), maxZoom: 4 }));
        const view = (await GroundSource.open({ trailview_rules: 'rules', layers } as unknown as PlannerConfig, BUDGETS.desktop.caps))!;
        const workers = async (z: number, tiles: [number, number][]) => {
            jobs.length = 0;
            for (const [x, y] of tiles) await view.pages(z, x, y, [0, 1], { weight: 0, band: 10 }, 0);
            return [...jobs];
        };
        expect(await workers(5, [[4, 6], [5, 6], [4, 7], [5, 7], [4, 6], [6, 6], [4, 8]])).toEqual([1, 1, 1, 1, 1, 0, 0]);
        expect(await workers(4, [[4, 6], [5, 6], [4, 7], [4, 6]])).toEqual([0, 1, 1, 0]);
    });
});

describe('the decode probe', () => {
    afterEach(() => vi.unstubAllGlobals());

    it('fails the ground once where a worker does not decode the bytes under a low alpha', async () => {
        const terminate = vi.fn();
        vi.stubGlobal('Worker', class {
            onmessage?: (event: { data: unknown }) => void;
            terminate = terminate;
            postMessage({ id }: { id: number }) {
                queueMicrotask(() => this.onmessage!({ data: { id, error: 'premultiplied' } }));
            }
        });
        opens.clear();
        opens.set('ground', async () => source(undefined, { trailview_format: 3 }));
        const config = { trailview_rules: 'rules', layers: { 'trailview-ground': 'ground' } } as unknown as PlannerConfig;
        await expect(GroundSource.open(config, BUDGETS.desktop.caps)).rejects.toThrow('premultiplied');
        expect(terminate).toHaveBeenCalledTimes(2);
    });
});
