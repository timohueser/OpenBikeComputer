/** Renders the covers of routes and rides in the background, one at a time in the whole browser, and stores them in the
 * library, with a map picture for a card whose record gets no cover. */
import type { CoverRecord, MapPicture, CoverItem } from '../library/records';
import type { Library } from '../library/store';
import { lineKey } from '../library/summary';
import { loadTrailView } from '../planner/trailview';
import { appearance } from '../theme.svelte';
import { canRenderStills } from '../trailview/gpu/adapter';
import type { Still, StillJob } from '../trailview/still';
import { TIME_ZONE, type View } from '../trailview/view';
import { pack } from './line';
import type { MapPictureMaker } from './map-picture';

export const WIDTH = 1920, HEIGHT = 1280;
/** A changed route waits this long after its last change, so several saves in a row give one cover. */
const SETTLE_MS = 30_000;
/** A tab that finds the lock of another tab tries again after this. */
const RETRY_MS = 10_000;
const MAX_TRIES = 3;
/** The asks of rows that wait: about two views of rows at 1440 × 900 px, so a scroll through a long list starts few
 * renders. */
const ROWS = 12;
const LOCK = 'obc-cover';

/** What the job uses of TrailView. A test gives fakes. */
export interface Renderer {
    /** The cover view of a line (`coverView`), or undefined when no view holds it or TrailView has no data there. */
    view(line: [number, number][], when: Pick<View, 'date' | 'time' | 'weather'>): Promise<View | undefined>;
    /** A still on the page's GPU device; it rejects with the named errors of `still`. */
    still(job: StillJob, signal: AbortSignal): Promise<Still>;
    /** Whether the planner shows TrailView, and a listener for each change. */
    trailViewOpen(): boolean;
    onTrailViewOpen(listener: () => void): () => void;
}

/** Changes when the covers of a line change, so that the job makes them again; map pictures keep theirs. */
const COVER_VERSION = 3;

/** The key that a cover keeps in its field `lineKey`: the line of the record and COVER_VERSION. */
export const coverKey = (item: CoverItem) => `${lineKey(item)}/${COVER_VERSION}`;

/** Whether the job has nothing left to do for the record: its cover is made, impossible or failed for its line. A page
 * asks for the cover of a record that is not settled, also when it shows the cover of an earlier line. */
export const settled = (item: CoverItem, cover: CoverRecord | undefined) => cover?.lineKey === coverKey(item) && cover.state !== 'waiting';

/** Where a cover part shows: a row of a list and a page ask for the cover, a card for the cover and else for the map
 * picture. Only the ROWS newest asks of rows wait, because a row asks again when it comes into view. */
export type Place = 'row' | 'card' | 'page';

/** Whether the job can still make the map picture of the theme for the line of the record: it has no cover image, and
 * the picture of its line has no image of the theme, no `none` and fewer than MAX_TRIES tries. */
export function wantsPicture(item: CoverItem, cover: CoverRecord | undefined, dark: boolean): boolean {
    const map = cover?.map?.lineKey === lineKey(item) ? cover.map : undefined;
    return !cover?.image && !map?.none && (map?.tries ?? 0) < MAX_TRIES && !map?.[dark ? 'dark' : 'light'];
}

let asked: ((id: string, place: Place, home?: Library) => void) | undefined;
/** The asks that come before a job starts. */
const early: [string, Place, Library?][] = [];

/** Asks for the cover of a route or a ride, if it has none for its line, and for a card also for the map picture. The
 * newest ask comes first. `home` holds the record, else the library of the job. */
export function wantCover(id: string, place: Place, home?: Library): void {
    if (asked) asked(id, place, home);
    else early.push([id, place, home]);
}

/**
 * Starts the cover job of the page. It renders the covers that `wantCover` asks for, and the cover of the planner's
 * route SETTLE_MS after its last change. For a card whose record gets no cover, it then makes the map picture of the
 * theme. It works only while the page is visible and online. A cover also waits while the planner shows TrailView; a
 * picture does not. Covers are off with no WebGPU or a coarse pointer and, once the job learns it, with a software renderer or after a still
 * that reached its time limit. Returns the function that stops the job.
 */
export function startCoverJob(library: Library, renderer: () => Promise<Renderer | undefined> = trailView, picture: () => Promise<MapPictureMaker> = mapPicture): () => void {
    if ((navigator as Navigator & { connection?: { saveData?: boolean } }).connection?.saveData) {
        asked = () => {};
        early.length = 0;
        return () => {};
    }
    // The records of two libraries can have one id, so a key names a record here and `records` has what it stands for.
    // `asks` holds the keys that a card, a page or the job asked for, until their work ends, and whether a card asked.
    // `rows` holds the waiting keys that only rows asked for, the oldest first. Only such a key leaves the queue unasked.
    const queue: string[] = [], asks = new Map<string, boolean>(), rows = new Set<string>();
    const records = new Map<string, { home: Library; id: string }>(), parked = new Set<string>(), settling = new Map<string, ReturnType<typeof setTimeout>>(), stops: (() => void)[] = [];
    // A phone gets no covers, as a browser with no WebGPU: its cards show the map picture.
    let engine: Promise<Renderer | undefined> | undefined, off = !('gpu' in navigator) || matchMedia('(pointer: coarse)').matches, busy = false, stopped = false;
    let rendering: AbortController | undefined, drawing: AbortController | undefined, retry: ReturnType<typeof setTimeout> | undefined;

    const stop = () => {
        stopped = true;
        rendering?.abort();
        drawing?.abort();
        clearTimeout(retry);
        for (const timer of settling.values()) clearTimeout(timer);
        for (const end of stops) end();
        if (asked === want) asked = undefined;
    };
    const want = (id: string, place: Place, home = library) => {
        const key = `${home.name} ${id}`;
        records.set(key, { home, id });
        // A row asks for the cover only, so with covers off it has nothing to ask for.
        if (place === 'row' && off) return;
        rows.delete(key);
        if (place !== 'row') asks.set(key, asks.get(key) || place === 'card');
        else if (!asks.has(key)) rows.add(key);
        if (queue.includes(key)) queue.splice(queue.indexOf(key), 1);
        queue.unshift(key);
        trim();
        void pump();
    };
    asked = want;
    const trim = () => {
        for (const old of rows) {
            if (rows.size <= ROWS) break;
            rows.delete(old);
            queue.splice(queue.indexOf(old), 1);
        }
    };
    /** A key that comes back to the queue unworked keeps its row ask, so the limit still counts it. */
    const requeue = (key: string, first: boolean) => {
        if (queue.includes(key)) return;
        if (first) queue.unshift(key);
        else queue.push(key);
        if (!asks.has(key)) rows.add(key);
        trim();
    };

    // The renderer loads at the first cover, so a page that asks for none does not load the engine.
    const load = () => engine ??= renderer().then(loaded => {
        if (!loaded) return undefined;
        stops.push(loaded.onTrailViewOpen(() => {
            if (loaded.trailViewOpen()) return rendering?.abort();
            for (const key of parked) requeue(key, false);
            parked.clear();
            void pump();
        }));
        return loaded;
    });
    const waits = () => stopped || document.hidden || !navigator.onLine;

    async function pump(): Promise<void> {
        if (busy || waits() || !queue.length) return;
        busy = true;
        try {
            while (queue.length && !waits()) {
                // An ask during the work puts the key in the queue again, for the line that its record has then.
                const key = queue.shift()!;
                rows.delete(key);
                const outcome = await navigator.locks.request(LOCK, { ifAvailable: true }, lock => lock && work(key));
                if (outcome === 'park') parked.add(key);
                else if (outcome === 'next') { if (!queue.includes(key)) asks.delete(key); }
                else requeue(key, true);
                if (!outcome) {
                    retry = setTimeout(() => void pump(), RETRY_MS);
                    return;
                }
            }
        } catch (error) {
            console.error('Cover job:', error);
            stop();
        } finally {
            busy = false;
        }
    }

    /** The work for one record, inside the lock. `stay` puts the record first in the queue again; `park` keeps it until
     * the planner closes TrailView. */
    async function work(key: string): Promise<'next' | 'stay' | 'park'> {
        const { home, id } = records.get(key)!, item = await home.coverItem(id);
        let cover = await home.cover(id);
        // A record that is gone.
        if (!item?.summary) return 'next';
        if (!off && !settled(item, cover)) {
            const loaded = await load();
            if (!loaded) off = true;
            else if (loaded.trailViewOpen()) return 'park';
            else {
                const outcome = await render(loaded, home, id, item, cover);
                if (outcome !== 'next') return outcome;
                cover = await home.cover(id);
            }
        }
        const coverless = off || (settled(item, cover) && cover!.state !== 'done');
        return !!asks.get(key) && coverless && wantsPicture(item, cover, appearance.dark) ? draw(home, id, item, cover) : 'next';
    }

    /** One cover. */
    async function render(loaded: Renderer, home: Library, id: string, item: CoverItem, old: CoverRecord | undefined): Promise<'next' | 'stay'> {
        const key = coverKey(item), tries = old?.lineKey === key ? old.tries : 0, controller = rendering = new AbortController();
        const line = Array.from({ length: item.summary!.line.length / 2 }, (_, i) => [item.summary!.line[2 * i], item.summary!.line[2 * i + 1]] as [number, number]);
        try {
            const view = await loaded.view(line, when(item));
            if (!view) {
                await home.saveCover({ id, lineKey: key, state: 'none', tries: 0, ...old?.map && { map: old.map } });
                return 'next';
            }
            if (controller.signal.aborted) return 'stay';
            const { image, points, credits } = await loaded.still({ view, width: WIDTH, height: HEIGHT, line, sideLight: !outside(item) }, controller.signal);
            await home.saveCover({ id, lineKey: key, state: 'done', image, points: pack(points!), credits, tries: 0 });
            return 'next';
        } catch (error) {
            const name = error instanceof Error ? error.name : '';
            if (name === 'aborted' || name === 'hidden') return 'stay';
            console.info(`Cover of ${id}:`, error);
            // The cover of an earlier line and the map picture stay.
            await home.saveCover({ ...old, id, lineKey: key, state: tries + 1 >= MAX_TRIES ? 'failed' : 'waiting', tries: tries + 1 });
            if (name === 'timeout') off = true;
            // After a lost device, the next still asks for a new one.
            return name === 'device-lost' ? 'stay' : 'next';
        } finally {
            rendering = undefined;
        }
    }

    /** The map picture of the theme. */
    async function draw(home: Library, id: string, item: CoverItem, old: CoverRecord | undefined): Promise<'next' | 'stay'> {
        const key = lineKey(item), dark = appearance.dark, controller = drawing = new AbortController();
        const map: MapPicture = old?.map?.lineKey === key ? old.map : { lineKey: key, tries: 0 };
        // A record with a picture and no cover waits for a cover.
        const cover: CoverRecord = old ?? { id, lineKey: coverKey(item), state: 'waiting', tries: 0 };
        // The browser keeps a failed import until the page loads again, so it counts no try; the next ask tries again.
        const make = await picture().catch((error: unknown) => void console.info('Map picture code:', error));
        if (!make) return 'next';
        try {
            const made = await make(item.summary!, dark, controller.signal);
            const next: MapPicture = made === 'none' ? { lineKey: key, tries: 0, none: true }
                : { ...map, tries: 0, points: made.points, credits: made.credits, [dark ? 'dark' : 'light']: made.image };
            await home.saveCover({ ...cover, map: next });
            return 'next';
        } catch (error) {
            const name = error instanceof Error ? error.name : '';
            if (name === 'aborted' || name === 'hidden') return 'stay';
            console.info(`Map picture of ${id}:`, error);
            await home.saveCover({ ...cover, map: { ...map, tries: map.tries + 1 } });
            return 'next';
        } finally {
            drawing = undefined;
        }
    }

    stops.push(library.onChange((store, id) => {
        if (store !== 'routes') return;
        clearTimeout(settling.get(id));
        settling.set(id, setTimeout(async () => {
            settling.delete(id);
            // Only the planner's route: a restored backup changes many routes.
            if (await library.state('active') !== id) return;
            const [item, cover] = await Promise.all([library.coverItem(id), library.cover(id)]);
            if (item?.summary && !settled(item, cover)) want(id, 'page');
        }, SETTLE_MS));
    }));
    for (const [target, event] of [[document, 'visibilitychange'], [window, 'online']] as const) {
        const listener = () => void pump();
        target.addEventListener(event, listener);
        stops.push(() => target.removeEventListener(event, listener));
    }
    for (const [id, place, home] of early.splice(0)) want(id, place, home);
    return stop;
}

/** Whether the record is a ride at its place. A ride on the trainer was not there: its cover has the light of a route. */
const outside = (item: CoverItem) => 'key' in item && !item.indoor;

/** The time of a cover: the middle of a ride, or the day of the last change of a route at 10:00, sunny. */
function when(item: CoverItem): Pick<View, 'date' | 'time' | 'weather'> {
    const at = new Date('key' in item ? (item.summary.start + item.summary.seconds / 2) * 1000 : item.updatedAt);
    // Swedish writes a date and a time as YYYY-MM-DD HH:MM.
    const [date, time] = new Intl.DateTimeFormat('sv-SE', { timeZone: TIME_ZONE, dateStyle: 'short', timeStyle: 'short' }).format(at).split(' ');
    return { date, time: outside(item) ? time : '10:00', weather: 'sunny' };
}

/** Undefined with no WebGPU or a software renderer, which loads no engine. */
async function trailView(): Promise<Renderer | undefined> {
    if (!await canRenderStills()) return undefined;
    const [start, { still }, { coverView }, { config }] = await Promise.all([
        loadTrailView(), import('../trailview/still'), import('../trailview/still-view'), import('../planner/map-data'),
    ]);
    return {
        view: (line, conditions) => coverView([line], config, { width: WIDTH, height: HEIGHT, ...conditions }),
        async still(job, signal) {
            const gpu = await start.requestGpu();
            if (!gpu) throw new Error('No WebGPU device.');
            return still(gpu, config, job, { signal });
        },
        trailViewOpen: start.trailViewOpen,
        onTrailViewOpen: start.onTrailViewOpen,
    };
}

/** The map code loads at the first picture, so the shell does not load MapLibre at its start. */
const mapPicture = () => import('./map-picture').then(module => module.mapPicture);
