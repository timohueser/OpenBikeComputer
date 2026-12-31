import { IDBFactory } from 'fake-indexeddb';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { CoverRecord, RouteRecord } from '../library/records';
import { Library } from '../library/store';
import type { Still, StillJob } from '../trailview/still';
import { lineKey } from '../library/summary';
import { coverKey, startCoverJob, wantCover, type Renderer } from './job';
import type { MapPictureMaker, MapPictureResult } from './map-picture';

// The engine and the still code: the job's own TrailView loads them only for a hardware adapter.
const loadTrailView = vi.hoisted(() => vi.fn(() => new Promise<never>(() => {})));
vi.mock('../planner/trailview', () => ({ loadTrailView }));
vi.mock('../trailview/still', () => ({}));
vi.mock('../trailview/still-view', () => ({}));

const route = (id: string, name = id, line = [8.38, 46.82, 8.42, 46.81]): RouteRecord => ({
    id, name, updatedAt: Date.UTC(2026, 7, 15), trip: {},
    summary: { line, heights: [null, null], bounds: [8.38, 46.81, 8.42, 46.82], lengthM: 3000, climbM: 0, highestM: null, seconds: 600, bike: 'road', days: 1 },
});
const result: Still = {
    image: new Blob(['cover']),
    points: { x: Float32Array.of(10, 20), y: Float32Array.of(10, 20), distance: Float32Array.of(900, 1200), visible: Uint8Array.of(1, 1) },
    credits: ['Terrain test data'],
};
const picture: MapPictureResult = { image: new Blob(['map']), points: { x: Float32Array.of(1, 2), y: Float32Array.of(1, 2), eye: Uint8Array.of(129, 129) }, credits: ['Map test data'] };
const failure = (name: string) => Object.assign(new Error(name), { name });

/** A fake TrailView: each still waits until the test settles it, or rejects as `still` does when its signal aborts. */
function fake() {
    const stills: { job: StillJob; resolve: (still: Still) => void; reject: (error: Error) => void }[] = [];
    const listeners = new Set<() => void>();
    let open = false;
    const renderer: Renderer = {
        view: async (_, when) => ({ lat: 46.8, lon: 8.4, heading: 0, pitch: -30, mode: 'fly', height: 3000, debug: 'off', plan: 'off', ...when }),
        still: (job, signal) => new Promise((resolve, reject) => {
            stills.push({ job, resolve, reject });
            signal.addEventListener('abort', () => reject(failure('aborted')));
        }),
        trailViewOpen: () => open,
        onTrailViewOpen: listener => { listeners.add(listener); return () => listeners.delete(listener); },
    };
    const setOpen = (value: boolean) => { open = value; listeners.forEach(listener => listener()); };
    return { renderer, stills, setOpen };
}

/** A fake map picture: each one waits until the test settles it. */
function fakePicture() {
    const calls: { resolve: (made: MapPictureResult | 'none') => void; reject: (error: Error) => void }[] = [];
    const maker: MapPictureMaker = (_, __, signal) => new Promise((resolve, reject) => {
        calls.push({ resolve, reject });
        signal.addEventListener('abort', () => reject(failure('aborted')));
    });
    return { maker, calls };
}

/** Lets the fake database and the job run, with no move of the fake clock. */
const settle = async () => { for (let i = 0; i < 30; i++) await new Promise(resolve => setImmediate(resolve)); };

let held = false;
const document = Object.assign(new EventTarget(), { hidden: false });
let library: Library, factory: IDBFactory, stops: (() => void)[], coarse = false;

beforeEach(() => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    vi.spyOn(console, 'info').mockImplementation(() => {});
    held = false;
    document.hidden = false;
    vi.stubGlobal('document', document);
    vi.stubGlobal('window', new EventTarget());
    coarse = false;
    vi.stubGlobal('matchMedia', (query: string) => ({ matches: coarse && query === '(pointer: coarse)' }));
    // One lock for all the jobs, as the browser has for all its tabs.
    vi.stubGlobal('navigator', {
        onLine: true,
        gpu: {},
        locks: {
            async request<T>(_: string, __: unknown, work: (lock: object | null) => Promise<T>) {
                if (held) return work(null);
                held = true;
                try { return await work({}); } finally { held = false; }
            },
        },
    });
    factory = new IDBFactory();
    library = new Library(factory);
    stops = [];
});

afterEach(() => {
    stops.forEach(stop => stop());
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
});

async function start(renderer: Renderer, on = library, picture = fakePicture().maker) {
    stops.push(startCoverJob(on, async () => renderer, async () => picture));
    await settle();
}

async function saved(...ids: string[]) {
    for (const id of ids) await library.saveRoute(route(id));
}

describe('the cover job', () => {
    it('renders one cover at a time in the whole browser, and skips a cover that another tab made', async () => {
        await saved('a');
        const first = fake(), second = fake();
        await start(first.renderer);
        wantCover('a', 'page');
        await settle();
        // The second tab asks for the same cover while the first renders it.
        await start(second.renderer, new Library(factory));
        wantCover('a', 'page');
        await settle();
        expect([first.stills.length, second.stills.length]).toEqual([1, 0]);
        first.stills[0].resolve(result);
        await settle();
        await vi.advanceTimersByTimeAsync(10_000);
        await settle();
        expect(second.stills).toHaveLength(0);
        const cover = await library.cover('a');
        expect(cover).toMatchObject({ state: 'done', lineKey: coverKey(route('a')), tries: 0, credits: ['Terrain test data'] });
        expect(cover?.points?.x).toEqual(Float32Array.of(10, 20));
        expect(first.stills[0].job).toMatchObject({ width: 1920, height: 1280, sideLight: true, view: { date: '2026-08-15', time: '10:00', weather: 'sunny' } });
    });

    it('renders the cover of a ride on the trainer into its own library, in the light of a route', async () => {
        const indoor = new Library(new IDBFactory()), { renderer, stills } = fake(), key = '20260815T190000Z';
        const { days: _, ...summary } = route(key).summary!;
        await indoor.keepRide({
            key, name: 'Indoors', source: 'file', format: 'fit', maxHr: null, ftp: null, indoor: { route: 'a', from: 0, to: 3000 },
            summary: { ...summary, start: Date.UTC(2026, 7, 15, 19) / 1000, seconds: 600, movingS: 600 },
        }, new Blob(['fit']));
        await start(renderer);
        wantCover(key, 'page', indoor);
        await settle();
        expect(stills[0].job).toMatchObject({ sideLight: true, view: { date: '2026-08-15', time: '10:00' } });
        stills[0].resolve(result);
        await settle();
        expect(await indoor.cover(key)).toMatchObject({ state: 'done' });
        expect(await library.cover(key)).toBeUndefined();
    });

    it('renders the covers of a ride and of its copy in the other library, which has the same id', async () => {
        const indoor = new Library(new IDBFactory(), 'obc-indoor'), { renderer, stills } = fake();
        await saved('a');
        await indoor.saveRoute(route('a'));
        document.hidden = true;
        await start(renderer);
        wantCover('a', 'row');
        wantCover('a', 'card', indoor);
        document.hidden = false;
        document.dispatchEvent(new Event('visibilitychange'));
        await settle();
        stills[0].resolve(result);
        await settle();
        stills[1].resolve(result);
        await settle();
        expect(await Promise.all([library.cover('a'), indoor.cover('a')])).toMatchObject([{ state: 'done' }, { state: 'done' }]);
    });

    it('waits while the page is hidden', async () => {
        await saved('a');
        const { renderer, stills } = fake();
        document.hidden = true;
        await start(renderer);
        wantCover('a', 'page');
        await settle();
        expect(stills).toHaveLength(0);
        document.hidden = false;
        document.dispatchEvent(new Event('visibilitychange'));
        await settle();
        expect(stills).toHaveLength(1);
    });

    it('stops a render when the planner opens TrailView, and renders it again when TrailView closes', async () => {
        await saved('a');
        const { renderer, stills, setOpen } = fake();
        await start(renderer);
        wantCover('a', 'page');
        await settle();
        setOpen(true);
        await settle();
        expect(await library.cover('a')).toBeUndefined();
        setOpen(false);
        await settle();
        expect(stills).toHaveLength(2);
    });

    it.each([
        ['hidden', undefined, 2],
        ['tiles-failed', { state: 'waiting', tries: 1 }, 1],
        ['device-lost', { state: 'waiting', tries: 1 }, 2],
        ['timeout', { state: 'waiting', tries: 1 }, 1],
    ])('after %s, it counts %o and renders %i stills of the record', async (name, cover, renders) => {
        await saved('a');
        const { renderer, stills } = fake();
        await start(renderer);
        wantCover('a', 'page');
        await settle();
        // A hidden page waits; here it is visible again at once.
        stills[0].reject(failure(name));
        await settle();
        document.dispatchEvent(new Event('visibilitychange'));
        await settle();
        expect(await library.cover('a')).toEqual(cover && expect.objectContaining(cover));
        expect(stills).toHaveLength(renders);
    });

    it('makes a map picture and no still for a card ask after a time limit', async () => {
        await saved('a', 'b');
        const { renderer, stills } = fake(), { maker, calls } = fakePicture();
        await start(renderer, library, maker);
        wantCover('a', 'page');
        await settle();
        stills[0].reject(failure('timeout'));
        await settle();
        wantCover('b', 'card');
        await settle();
        expect([stills.length, calls.length]).toEqual([1, 1]);
    });

    it('marks a cover as failed after three tries, also of earlier sessions', async () => {
        await saved('a');
        await library.saveCover({ id: 'a', lineKey: coverKey(route('a')), state: 'waiting', tries: 2 });
        const { renderer, stills } = fake();
        await start(renderer);
        wantCover('a', 'page');
        await settle();
        stills[0].reject(failure('tiles-failed'));
        await settle();
        expect(await library.cover('a')).toMatchObject({ state: 'failed', tries: 3 });
        wantCover('a', 'page');
        await settle();
        expect(stills).toHaveLength(1);
    });

    it('renders the planner route 30 s after its line changes, and not after a new name', async () => {
        const { renderer, stills } = fake();
        await start(renderer);
        await library.saveRoute(route('a'));
        await library.setState('active', 'a');
        await settle();
        await vi.advanceTimersByTimeAsync(29_000);
        await settle();
        expect(stills).toHaveLength(0);
        await vi.advanceTimersByTimeAsync(1_000);
        await settle();
        expect(stills).toHaveLength(1);
        stills[0].resolve(result);
        await settle();
        await library.saveRoute(route('a', 'New name'));
        await settle();
        await vi.advanceTimersByTimeAsync(30_000);
        await settle();
        expect(stills).toHaveLength(1);
        await library.saveRoute(route('a', 'New name', [8.38, 46.82, 8.45, 46.8]));
        await settle();
        await vi.advanceTimersByTimeAsync(30_000);
        await settle();
        expect(stills).toHaveLength(2);
    });

    it('renders no cover for a saved route that is not the open plan, such as an imported one', async () => {
        const { renderer, stills } = fake();
        await start(renderer);
        await library.setState('active', 'a');
        await saved('a', 'b');
        await settle();
        await vi.advanceTimersByTimeAsync(30_000);
        await settle();
        expect(stills.map(still => still.job.line)).toHaveLength(1);
        stills[0].resolve(result);
        await settle();
        expect(await library.cover('b')).toBeUndefined();
    });

    it('renders a record again when it is asked for during its render, for the new line', async () => {
        await saved('a');
        const { renderer, stills } = fake();
        await start(renderer);
        wantCover('a', 'page');
        await settle();
        const line = [8.38, 46.82, 8.45, 46.8];
        await library.saveRoute(route('a', 'a', line));
        wantCover('a', 'page');
        stills[0].resolve(result);
        await settle();
        expect(stills).toHaveLength(2);
        expect(stills[1].job.line?.flat()).toEqual(line);
    });

    it('stores no cover for a route that is deleted during its render', async () => {
        await saved('a');
        const { renderer, stills } = fake();
        await start(renderer);
        wantCover('a', 'page');
        await settle();
        await library.removeRoute('a');
        stills[0].resolve(result);
        await settle();
        expect(await library.cover('a')).toBeUndefined();
    });

    it('keeps the 12 newest asks of rows that wait, and does no work for an older one', async () => {
        const ids = Array.from({ length: 14 }, (_, i) => `r${i}`);
        await saved(...ids);
        const { renderer, stills } = fake();
        await start(renderer);
        // The first ask goes into work at once; the 13 after it wait, and the oldest of them leaves the queue.
        for (const id of ids) wantCover(id, 'row');
        await settle();
        for (let i = 0; i < stills.length; i++) {
            stills[i].resolve(result);
            await settle();
        }
        expect(stills).toHaveLength(13);
        expect(await library.cover('r1')).toBeUndefined();
    });

    it('keeps at most 12 asks of rows that wait while another tab holds the lock', async () => {
        const ids = Array.from({ length: 13 }, (_, i) => `r${i}`);
        await saved(...ids);
        const { renderer, stills } = fake();
        await start(renderer);
        held = true;
        for (const id of ids) wantCover(id, 'row');
        await settle();
        held = false;
        await vi.advanceTimersByTimeAsync(10_000);
        await settle();
        for (let i = 0; i < stills.length; i++) {
            stills[i].resolve(result);
            await settle();
        }
        expect(stills).toHaveLength(12);
    });

    it('keeps the ask of a card and of the planner route after 13 later asks of rows', async () => {
        const rows = Array.from({ length: 13 }, (_, i) => `r${i}`);
        await saved('busy', 'card', 'plan', ...rows);
        const { renderer, stills } = fake();
        await start(renderer);
        wantCover('busy', 'row');
        wantCover('card', 'card');
        await library.setState('active', 'plan');
        await library.saveRoute(route('plan'));
        await settle();
        await vi.advanceTimersByTimeAsync(30_000);
        await settle();
        for (const id of rows) wantCover(id, 'row');
        await settle();
        for (let i = 0; i < stills.length; i++) {
            stills[i].resolve(result);
            await settle();
        }
        expect(stills).toHaveLength(15);
        for (const id of ['card', 'plan']) expect(await library.cover(id)).toMatchObject({ state: 'done' });
        expect(await library.cover('r0')).toBeUndefined();
    });

    it('keeps the ask of a card in work after an ask of its row and 13 later asks of rows, while another tab holds the lock', async () => {
        const rows = Array.from({ length: 13 }, (_, i) => `r${i}`);
        await saved('card', ...rows);
        const { renderer, stills } = fake();
        await start(renderer);
        held = true;
        wantCover('card', 'card');
        wantCover('card', 'row');
        // The card comes back to the queue before the other rows ask.
        await settle();
        for (const id of rows) wantCover(id, 'row');
        await settle();
        held = false;
        await vi.advanceTimersByTimeAsync(10_000);
        await settle();
        for (let i = 0; i < stills.length; i++) {
            stills[i].resolve(result);
            await settle();
        }
        expect(await library.cover('card')).toMatchObject({ state: 'done' });
    });

    it('does nothing for an ask before or after it starts when the browser saves data', async () => {
        await saved('a', 'b');
        (navigator as { connection?: object }).connection = { saveData: true };
        const { renderer, stills } = fake();
        wantCover('a', 'card');
        await start(renderer);
        wantCover('b', 'card');
        await settle();
        // A later job finds no ask that waits.
        (navigator as { connection?: object }).connection = { saveData: false };
        await start(renderer);
        expect(stills).toHaveLength(0);
    });

    it('keeps an ask that comes before the job starts', async () => {
        await saved('a');
        const { renderer, stills } = fake();
        wantCover('a', 'page');
        await start(renderer);
        expect(stills).toHaveLength(1);
    });
});

describe('the map picture', () => {
    /** A job with no WebGPU. */
    async function noGpu() {
        delete (navigator as { gpu?: object }).gpu;
        const renderer = vi.fn<() => Promise<Renderer>>(), { maker, calls } = fakePicture();
        stops.push(startCoverJob(library, renderer, async () => maker));
        await settle();
        return { renderer, calls };
    }

    it('comes with no WebGPU for a card and not for a page, and TrailView does not load', async () => {
        await saved('a', 'b');
        const { renderer, calls } = await noGpu();
        wantCover('b', 'page');
        wantCover('a', 'card');
        await settle();
        expect(calls).toHaveLength(1);
        calls[0].resolve(picture);
        await settle();
        expect(calls).toHaveLength(1);
        expect(renderer).not.toHaveBeenCalled();
        expect(await library.cover('a')).toMatchObject({
            state: 'waiting', tries: 0, map: { lineKey: lineKey(route('a')), tries: 0, light: expect.any(Blob), credits: ['Map test data'] },
        });
        expect(await library.cover('b')).toBeUndefined();
    });

    it('does not come for a row: with covers off, a row asks for nothing, and a card then gets the picture', async () => {
        await saved('a');
        const { calls } = await noGpu(), item = vi.spyOn(library, 'item');
        wantCover('a', 'row');
        wantCover('a', 'row');
        await settle();
        expect([calls.length, item.mock.calls.length]).toEqual([0, 0]);
        wantCover('a', 'card');
        await settle();
        expect(calls).toHaveLength(1);
    });

    it('comes in place of a cover with a coarse pointer, as on a phone', async () => {
        await saved('a');
        coarse = true;
        const renderer = vi.fn<() => Promise<Renderer>>(), { maker, calls } = fakePicture();
        stops.push(startCoverJob(library, renderer, async () => maker));
        wantCover('a', 'card');
        await settle();
        expect(calls).toHaveLength(1);
        expect(renderer).not.toHaveBeenCalled();
    });

    it('waits while a cover renders, and comes after a cover that is not possible', async () => {
        const { renderer, stills } = fake(), { maker, calls } = fakePicture(), view = renderer.view;
        renderer.view = async (line, when) => line[0][0] === 9 ? undefined : view(line, when);
        await library.saveRoute(route('a'));
        await library.saveRoute(route('b', 'b', [9, 47, 9.1, 47]));
        await start(renderer, library, maker);
        wantCover('a', 'card');
        await settle();
        expect([stills.length, calls.length]).toEqual([1, 0]);
        wantCover('b', 'card');
        stills[0].resolve(result);
        await settle();
        expect(calls).toHaveLength(1);
        calls[0].resolve(picture);
        await settle();
        expect(await library.cover('b')).toMatchObject({ state: 'none', map: { light: expect.any(Blob) } });
        expect((await library.cover('a'))?.map).toBeUndefined();
    });

    it.each([
        ['none', 1, { none: true }],
        ['tiles-failed', 3, { tries: 3 }],
    ])('stops for its line after %s, at %i pictures', async (end, count, map) => {
        await saved('a');
        const { calls } = await noGpu();
        for (let i = 0; i < 4; i++) {
            wantCover('a', 'card');
            await settle();
            if (end === 'none') calls[i]?.resolve('none');
            else calls[i]?.reject(failure(end));
            await settle();
        }
        expect(calls).toHaveLength(count);
        expect((await library.cover('a'))?.map).toMatchObject(map);
    });

    it('goes when the cover is done', async () => {
        await saved('a');
        const waiting: CoverRecord = { id: 'a', lineKey: coverKey(route('a')), state: 'waiting', tries: 1, map: { lineKey: lineKey(route('a')), tries: 0, light: new Blob(['map']) } };
        await library.saveCover(waiting);
        const { renderer, stills } = fake();
        await start(renderer);
        wantCover('a', 'card');
        await settle();
        stills[0].resolve(result);
        await settle();
        expect(await library.cover('a')).toMatchObject({ state: 'done' });
        expect((await library.cover('a'))?.map).toBeUndefined();
    });

    it('asks for the renderer one time, and with none makes map pictures', async () => {
        await saved('a', 'b');
        const { maker, calls } = fakePicture(), load = vi.fn(async () => undefined);
        stops.push(startCoverJob(library, load, async () => maker));
        wantCover('a', 'card');
        await settle();
        calls[0].resolve(picture);
        await settle();
        wantCover('b', 'card');
        await settle();
        expect([load.mock.calls.length, calls.length]).toEqual([1, 2]);
    });

    it('loads the engine only after the adapter is a hardware one', async () => {
        for (const [isFallbackAdapter, loads] of [[true, 0], [false, 1]] as const) {
            await saved('a');
            loadTrailView.mockClear();
            const requestAdapter = vi.fn(async () => ({ info: { isFallbackAdapter, vendor: '', architecture: '', description: '' } }));
            (navigator as { gpu?: object }).gpu = { requestAdapter };
            const stop = startCoverJob(library, undefined, async () => fakePicture().maker);
            wantCover('a', 'card');
            await settle();
            stop();
            expect([requestAdapter.mock.calls.length, loadTrailView.mock.calls.length]).toEqual([1, loads]);
        }
    });

    it('counts no try when its code fails to load', async () => {
        await saved('a');
        delete (navigator as { gpu?: object }).gpu;
        stops.push(startCoverJob(library, vi.fn(), () => Promise.reject(new Error('Failed to fetch dynamically imported module'))));
        wantCover('a', 'card');
        await settle();
        expect(await library.cover('a')).toBeUndefined();
    });
});
