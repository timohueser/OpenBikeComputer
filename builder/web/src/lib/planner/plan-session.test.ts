import { IDBFactory } from 'fake-indexeddb';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { emptyTrip, orderedRoutePoints, planTitle, setDays, type RoutePoint, type Trip } from './editor';
import type { Coordinate } from './geo';
import { initCore } from '../core/bridge';
import { Library } from '../library/store';
import { newPlan } from './library';
import { PlanSession } from './plan-session.svelte';
import { placeAt } from './place-index';
import * as routing from './routing';
import { routeService } from '../../../test-support/planner/route-service';
import { testLine } from '../../../test-support/planner/trip';

// The setup loads the core; a test makes the session's next load fail or wait.
vi.mock('../core/bridge', async original => {
    const bridge = await original<typeof import('../core/bridge')>();
    return { ...bridge, initCore: vi.fn(bridge.initCore) };
});
const coreLoads = vi.mocked(initCore);
vi.mock('./place-index', async original => ({ ...await original<typeof import('./place-index')>(), placeAt: vi.fn(async () => null) }));

const point = (id: string, kind: RoutePoint['kind'], coordinate: Coordinate): RoutePoint => ({ id, kind, label: id, coordinate });
// A route whose day count the rider set, so the planner does not guess it.
const plan: Trip = { ...emptyTrip(), daysSet: true, points: [point('start', 'start', [8, 48]), point('finish', 'finish', [8.1, 48])] };
const moved = (trip: Trip, lon: number): Trip => ({ ...trip, points: trip.points.map(p => p.id === 'finish' ? { ...p, coordinate: [lon, 48] } : p) });

/** The stub route service and a switch that holds the next answers until `release`. */
function service() {
    const answer = routeService();
    let held: Promise<void> | undefined, release = () => {};
    const fetch = vi.fn(async (url: string, init: RequestInit): Promise<unknown> => {
        await held;
        return answer(url, init);
    });
    vi.stubGlobal('fetch', fetch);
    return {
        fetch,
        hold() { held = new Promise(resolve => release = () => { held = undefined; resolve(); }); },
        release: () => release(),
    };
}

/** The `sessionStorage` of one tab: a reload of the tab keeps it. */
function tab(items = new Map<string, string>()) {
    vi.stubGlobal('sessionStorage', { getItem: (key: string) => items.get(key) ?? null, setItem: (key: string, value: string) => items.set(key, value),
        removeItem: (key: string) => items.delete(key) });
    return items;
}

/** The Web Locks of the origin, which all tabs share. */
function locks() {
    const held: string[] = [];
    type Work = (lock: object | null) => unknown;
    vi.stubGlobal('navigator', { locks: {
        async request(name: string, ...args: [Work] | [{ ifAvailable: boolean }, Work]) {
            const work = args.at(-1) as Work;
            if (args.length > 1 && held.includes(name)) return work(null);
            held.push(name);
            try { return await work({ name }); } finally { held.splice(held.indexOf(name), 1); }
        },
    } });
}

beforeEach(() => { tab(); locks(); });
afterEach(() => { vi.unstubAllGlobals(); vi.restoreAllMocks(); });

const active = async (library: Library) => {
    const id = await library.state('active');
    return id ? library.route(id) : undefined;
};

describe('plan session', () => {
    it('shows the last routed trip while a line is calculated, no line after a failure, and undoes without a request', async () => {
        const routes = service();
        const session = new PlanSession();
        session.commit(plan);
        await vi.waitFor(() => expect(session.line).toBeDefined());
        const first = session.line;
        routes.hold();
        session.commit(moved(plan, 8.2));
        expect([session.stale, session.shown.trip, session.shown.line]).toEqual([true, plan, first]);
        routes.release();
        await vi.waitFor(() => expect(session.stale).toBe(false));
        expect(session.shown.trip).toBe(session.trip);
        expect(session.shown.line?.coordinates.at(-1)).toEqual([8.2, 48]);
        routes.fetch.mockResolvedValueOnce({ ok: false, json: async () => ({ code: 'no_path', message: 'No legal route.' }) });
        session.commit(moved(plan, 8.3));
        await vi.waitFor(() => expect(session.routeError).toBe('No legal route.'));
        expect([session.stale, session.shown.line]).toEqual([false, undefined]);
        session.retry();
        await vi.waitFor(() => expect(session.line).toBeDefined());
        const requests = routes.fetch.mock.calls.length;
        expect([session.undo(), session.undo(), session.canUndo, session.canRedo]).toEqual([true, true, true, true]);
        expect([session.trip, session.line]).toEqual([plan, first]);
        expect(session.redo()).toBe(true);
        expect(session.line?.coordinates.at(-1)).toEqual([8.2, 48]);
        expect(routes.fetch).toHaveBeenCalledTimes(requests);
    });

    it('drops the late answer or failure of a route request that a later edit replaced', async () => {
        const routes = service();
        const answer = routes.fetch.getMockImplementation()!;
        let late = () => {};
        const held = (reply: typeof answer) => routes.fetch.mockImplementationOnce(async (...args) => {
            await new Promise<void>(resolve => late = resolve);
            return reply(...args);
        });
        const settle = () => new Promise(resolve => setTimeout(resolve, 20));
        const session = new PlanSession();
        held(answer);
        session.commit(plan);
        session.commit(moved(plan, 8.2));
        await vi.waitFor(() => expect(session.line?.coordinates.at(-1)).toEqual([8.2, 48]));
        late();
        await settle();
        // The next edit shows the last line while its own is calculated.
        routes.hold();
        session.commit(moved(plan, 8.25));
        expect(session.shown.line?.coordinates.at(-1)).toEqual([8.2, 48]);
        routes.release();
        await vi.waitFor(() => expect(session.line?.coordinates.at(-1)).toEqual([8.25, 48]));
        held(async () => ({ ok: false, json: async () => ({ code: 'no_path', message: 'No legal route.' }) }));
        session.commit(moved(plan, 8.3));
        session.commit(moved(plan, 8.4));
        await vi.waitFor(() => expect(session.line?.coordinates.at(-1)).toEqual([8.4, 48]));
        late();
        await settle();
        expect(session.routeError).toBe('');
    });

    it('takes a rename of another page over its own later save, deletes its plan after a rename, and opens an empty plan when another page removes its plan', async () => {
        service();
        const library = new Library(new IDBFactory()), session = new PlanSession();
        await session.start(library);
        session.commit(plan);
        await vi.waitFor(() => expect(session.line).toBeDefined());
        expect(await session.save('Lake')).toBe(true);
        const id = session.plan.id;
        await library.renameRoute(id, 'Lake loop');
        await vi.waitFor(() => expect(session.plan.name).toBe('Lake loop'));
        session.commit({ ...moved(plan, 8.2), mode: 'trip' });
        expect(await session.save()).toBe(true);
        expect(await library.route(id)).toMatchObject({ name: 'Lake loop', trip: { points: moved(plan, 8.2).points } });
        await session.rename(session.plan, 'Lake round');
        await vi.waitFor(() => expect(session.plan.name).toBe('Lake round'));
        const other = (await library.saveRoute({ ...newPlan(plan, 'Older'), updatedAt: 0 })).id;
        await session.listPlans();
        const undo = await session.remove(session.plan);
        expect([await library.route(id), session.plans.map(p => p.name)]).toEqual([undefined, ['Older']]);
        // The empty plan after a delete is a one-day route, also when the deleted route was a multi-day trip.
        expect(session.trip.mode).toBe('route');
        // The Undo puts the stored route back at its place in the list, and the new plan stays open.
        const open = session.plan.id;
        expect(await undo!()).toBe(true);
        expect([session.plans.map(p => p.id), session.plan.id]).toEqual([[id, other], open]);
        expect(await library.route(id)).toMatchObject({ name: 'Lake round', trip: { points: moved(plan, 8.2).points } });

        session.commit({ ...plan, mode: 'trip' });
        await vi.waitFor(() => expect(session.line).toBeDefined());
        await session.save('Second');
        const second = session.plan.id;

        await library.removeRoute(second);
        await vi.waitFor(() => expect(session.plan.id).not.toBe(second));
        expect([session.trip.points, session.trip.mode, session.saveError]).toEqual([[], 'route', '']);
        session.close();
    });

    it('drops late picker reads after a rename or close, and opens only the latest selection', async () => {
        const session = new PlanSession(), library = new Library(new IDBFactory());
        await session.start(library);
        const first = await library.saveRoute(newPlan(emptyTrip(), 'First'));
        const second = await library.saveRoute(newPlan(emptyTrip(), 'Second'));
        const snapshot = await library.routeList();
        let release!: () => void;
        const delayedList = () => new Promise<typeof snapshot>(resolve => release = () => resolve(snapshot));
        const list = vi.spyOn(library, 'routeList').mockImplementationOnce(delayedList);
        const opening = session.listPlans();
        await vi.waitFor(() => expect(list).toHaveBeenCalledOnce());
        await library.renameRoute(first.id, 'Latest');
        await vi.waitFor(() => expect(session.plans[0].name).toBe('Latest'));
        release();
        await opening;
        expect(session.plans[0]).not.toHaveProperty('trip');
        expect(session.plans[0].name).toBe('Latest');

        list.mockImplementationOnce(delayedList);
        const reopening = session.listPlans();
        await vi.waitFor(() => expect(list).toHaveBeenCalledTimes(3));
        session.closeList();
        release();
        await reopening;
        expect(session.plans).toEqual([]);

        const read = vi.spyOn(library, 'route').mockImplementationOnce(() => new Promise(resolve => release = () => resolve(first)));
        const previous = session.open(first.id);
        await vi.waitFor(() => expect(read).toHaveBeenCalledOnce());
        expect(await session.open(second.id)).toBe(true);
        release();
        expect(await previous).toBe(false);
        expect(session.plan.id).toBe(second.id);
        expect(await library.state('active')).toBe(second.id);

        read.mockImplementationOnce(() => new Promise(resolve => release = () => resolve(first)));
        const stale = session.open(first.id);
        await vi.waitFor(() => expect(read).toHaveBeenCalledTimes(3));
        await library.renameRoute(first.id, 'Changed again');
        release();
        expect(await stale).toBe(false);
        expect(session.plan.id).toBe(second.id);
        session.close();
    });

    it('restores the displayed plan after cancellation during the active write, unless another selection won', async () => {
        const session = new PlanSession(), library = new Library(new IDBFactory());
        await session.start(library);
        const first = await library.saveRoute(newPlan(emptyTrip(), 'First'));
        const second = await library.saveRoute(newPlan(emptyTrip(), 'Second'));
        const third = await library.saveRoute(newPlan(emptyTrip(), 'Third'));
        expect(await session.open(first.id)).toBe(true);
        const write = library.setState.bind(library);
        const state = vi.spyOn(library, 'setState');
        for (const newer of [false, true]) {
            state.mockImplementationOnce(async (key, value) => {
                await write(key, value);
                await library.renameRoute(second.id, newer ? 'Again' : 'Renamed');
                if (newer) await session.open(third.id);
            });
            expect(await session.open(second.id)).toBe(false);
            expect(session.plan.id).toBe(newer ? third.id : first.id);
            expect(await library.state('active')).toBe(session.plan.id);
        }
        session.close();
    });

    it('keeps the picker busy across a download and clears only a recovered list error', async () => {
        const session = new PlanSession(), library = new Library(new IDBFactory());
        await session.start(library);
        const route = await library.saveRoute(newPlan(emptyTrip(), 'Lake'));
        const list = vi.spyOn(library, 'routeList').mockRejectedValueOnce(new Error('Read failed'));
        expect(await session.listPlans()).toBe(false);
        expect(session.libraryError).toBeTruthy();
        await library.renameRoute(route.id, 'Hill');
        await vi.waitFor(() => expect(session.libraryError).toBe(''));
        let release!: () => void;
        const snapshot = await library.routeList();
        list.mockImplementationOnce(() => new Promise(resolve => release = () => resolve(snapshot)));
        const reading = session.listPlans();
        await vi.waitFor(() => expect(release).toBeDefined());
        session.download({ id: 'missing' });
        await vi.waitFor(() => expect(session.libraryError).toContain('deleted'));
        expect(session.busy).toBe(true);
        release();
        await reading;
        expect(session.busy).toBe(false);
        expect(session.libraryError).toContain('deleted');
        session.close();
    });

    it('duplicates a plan that is not open with its summary', async () => {
        service();
        const session = new PlanSession();
        await session.start(new Library(new IDBFactory()));
        session.commit(plan);
        await vi.waitFor(() => expect(session.line).toBeDefined());
        await session.save('First');
        const first = session.plan;
        expect(await session.newPlan()).toBe(true);
        expect(await session.duplicate(first)).toBe(true);
        expect(session.plan.id).not.toBe(first.id);
        expect(session.plan.summary).toEqual(first.summary);
        expect(first.summary).not.toBeNull();
        session.close();
    });

    it('counts the saved records that are not plans, and deletes them on request', async () => {
        service();
        const factory = new IDBFactory(), library = new Library(factory), session = new PlanSession();
        await session.start(library);
        await library.saveRoute({ id: 'no-trip', name: '', updatedAt: 1, summary: null, trip: {} });
        const db = await new Promise<IDBDatabase>(resolve => { const request = factory.open('obc-library'); request.onsuccess = () => resolve(request.result); });
        const tx = db.transaction('routes', 'readwrite');
        tx.objectStore('routes').put({ id: 'no-record' });
        await new Promise(resolve => tx.oncomplete = resolve);
        db.close();
        expect(await session.listPlans()).toBe(true);
        expect(session.unreadable).toBe(2);
        expect(await session.removeUnreadable()).toBe(true);
        expect([session.unreadable, (await library.routeList()).unreadable, await library.routes()]).toEqual([0, [], []]);
        session.close();
    });

    it('saves the plan with the summary of its line, and calculates the line again when the plan opens', async () => {
        const routes = service();
        const factory = new IDBFactory();
        const first = new PlanSession();
        await first.start(new Library(factory));
        first.commit(plan);
        await vi.waitFor(() => expect(first.line).toBeDefined());
        await first.save('Lake');
        const library = new Library(factory);
        const saved = (await active(library))!;
        expect(saved.trip).toEqual(plan);
        expect(saved.summary).toMatchObject({ line: [8, 48, 8.1, 48], days: 1, bike: 'touring', bounds: [8, 48, 8.1, 48] });
        expect(saved.summary!.lengthM).toBeCloseTo(7440, -2);
        first.close();
        const opened = vi.fn();
        tab();
        const second = new PlanSession(opened);
        await second.start(new Library(factory));
        expect(opened).toHaveBeenCalledOnce();
        expect([second.trip, second.canUndo]).toEqual([plan, false]);
        await vi.waitFor(() => expect(second.line).toBeDefined());
        expect(routes.fetch).toHaveBeenCalledTimes(2);
        await library.close();
    });

    it('guesses the day count of each new line in the Undo step of the edit, with one draft write, until the rider sets it', async () => {
        // Riding hours by the number of route points.
        const hours: Record<number, number> = { 2: 25, 3: 40, 4: 60 };
        vi.spyOn(routing, 'calculateLine').mockImplementation(async trip => {
            const line = testLine(trip), seconds = hours[orderedRoutePoints(trip).length] * 3600;
            return { ...line, elapsed: line.elapsed.map(s => s * seconds / line.seconds), seconds };
        });
        const session = new PlanSession(), library = new Library(new IDBFactory()), saved: number[] = [];
        await session.start(library);
        vi.spyOn(library, 'saveDraft').mockImplementation(async draft => { saved.push((draft.trip as Trip).days); });
        const visit = (trip: Trip, id: string): Trip => ({ ...trip, routeOrder: [...trip.routeOrder, id], points: [...trip.points, point(id, 'waypoint', [8.05, 48.1])] });
        // Only a multi-day trip has a guessed count.
        session.commit({ ...plan, mode: 'trip', daysSet: undefined });
        await vi.waitFor(() => expect(session.trip.days).toBe(4));
        session.commit(visit(session.trip, 'a'));
        // A step of the same route before its line arrives.
        session.commit({ ...session.trip, stay: ['camp'] });
        await vi.waitFor(() => expect(session.trip.days).toBe(6));
        expect(saved).toEqual([3, 4, 4, 4, 6]);
        expect(session.undo()).toBe(true);
        expect([session.trip.routeOrder, session.trip.stay, session.trip.days]).toEqual([['a'], undefined, 6]);
        expect(session.undo()).toBe(true);
        expect([session.trip.routeOrder, session.trip.days]).toEqual([[], 4]);
        session.redo(); session.redo();
        session.commit(setDays(session.trip, 5));
        session.commit(visit(session.trip, 'b'));
        await vi.waitFor(() => expect(session.line).toBeDefined());
        expect(session.trip).toMatchObject({ days: 5, daysSet: true });
    });

    it('names an automatic endpoint in the open step only while it stays put, and unnames it when it moves', () => {
        vi.spyOn(routing, 'calculateLine').mockImplementation(async trip => testLine(trip));
        const session = new PlanSession();
        session.commit({ ...plan, points: plan.points.map(p => p.id === 'start' ? { ...p, label: 'Start', autoLabel: true } : p) });
        session.autoName('start', [8, 48], 'Sempach');
        // A late answer for an earlier position, and a name for a point that the rider named.
        session.autoName('start', [7.9, 48], 'Elsewhere');
        session.autoName('finish', [8.1, 48], 'Elsewhere');
        expect(planTitle(session.trip)).toBe('Sempach → finish');
        expect([session.undo(), session.trip.points, session.redo(), planTitle(session.trip)]).toEqual([true, [], true, 'Sempach → finish']);
        session.movePoint('start', [8.02, 48]);
        session.movePoint('finish', [8.2, 48]);
        expect(session.trip.points.map(p => [p.label, p.autoLabel])).toEqual([['Start', true], ['finish', undefined]]);
        session.close();
    });

    it('changes the pace and the guessed days in one Undo step with no route request, and starts a new plan at Moderate', async () => {
        service();
        const calculate = vi.spyOn(routing, 'calculateLine').mockImplementation(async trip => {
            const line = testLine(trip), seconds = 25 * 3600;
            return { ...line, elapsed: line.elapsed.map(s => s * seconds / line.seconds), seconds };
        });
        const session = new PlanSession();
        await session.start(new Library(new IDBFactory()));
        session.commit({ ...plan, mode: 'trip', daysSet: undefined });
        await vi.waitFor(() => expect(session.trip.days).toBe(4));
        session.commit({ ...session.trip, pace: 'fast' });
        expect([session.trip.days, session.stale]).toEqual([3, false]);
        expect(session.undo()).toBe(true);
        expect([session.trip.pace, session.trip.days]).toEqual([undefined, 4]);
        expect(calculate).toHaveBeenCalledOnce();
        session.redo();
        expect(await session.newPlan()).toBe(true);
        expect([session.trip.pace, session.trip.mode]).toEqual([undefined, 'route']);
        session.close();
    });
});

describe('save and draft', () => {
    let routes: ReturnType<typeof service>;
    const sessions: PlanSession[] = [];
    beforeEach(() => { routes = service(); });
    afterEach(() => { for (const session of sessions.splice(0)) session.close(); });

    /** A session on a new library, with the library and its database. The test closes it at its end. */
    async function open(factory = new IDBFactory()) {
        const library = new Library(factory), session = new PlanSession();
        sessions.push(session);
        await session.start(library);
        return { session, library, factory };
    }
    /** A session whose route "Lake loop" is stored as `plan`, with the id of the route. */
    async function storedRoute() {
        const opened = await open();
        opened.session.commit(plan);
        await opened.session.save('Lake loop');
        return { ...opened, id: opened.session.plan.id };
    }
    const draftTrip = async (library: Library, id: string) => (await library.draft(id))?.trip as Trip | undefined;
    const settled = (session: PlanSession) => session.saved();

    it('writes each edit to the draft and not to the route, and Undo back to the clean step deletes the draft', async () => {
        const { session, library } = await open();
        expect([session.stored, session.changed, session.canSave]).toEqual([false, false, false]);
        session.commit(plan);
        await vi.waitFor(() => expect(session.line).toBeDefined());
        await settled(session);
        const id = session.plan.id;
        expect([session.changed, session.canSave, sessionStorage.getItem('obc-draft')]).toEqual([true, true, id]);
        expect([await library.routes(), await draftTrip(library, id)]).toEqual([[], plan]);
        session.undo();
        await settled(session);
        expect([session.changed, await library.draft(id), sessionStorage.getItem('obc-draft')]).toEqual([false, undefined, null]);
        vi.spyOn(library, 'saveRoute').mockRejectedValueOnce(new Error('Full'));
        expect([await session.save('Empty'), session.changed]).toEqual([false, false]);
    });

    it('stores null for a save before the line, writes only the summary when the line arrives, and writes no draft for it', async () => {
        const { session, library } = await open();
        routes.hold();
        session.commit(plan);
        const drafts = vi.spyOn(library, 'saveDraft'), saves = vi.spyOn(library, 'saveRoute');
        const saving = session.save('Lake loop');
        routes.release();
        expect(await saving).toBe(true);
        const id = session.plan.id;
        expect(saves.mock.calls[0][0]).toMatchObject({ name: 'Lake loop', summary: null });
        expect([session.stored, session.changed, session.canSave, await library.draft(id)]).toEqual([true, false, false, undefined]);
        await vi.waitFor(async () => expect((await library.route(id))?.summary).not.toBeNull());
        expect([drafts.mock.calls.length, (await library.route(id))!.updatedAt]).toEqual([0, session.plan.updatedAt]);
        expect(await library.state('active')).toBe(id);
    });

    it('keeps the error of a draft write when a write that was called before it succeeds after it', async () => {
        const { session, library } = await open();
        routes.hold();
        session.commit(plan);
        const saving = session.save('Lake loop');
        let end!: () => void;
        const summary = vi.spyOn(library, 'setSummary').mockImplementationOnce(() => new Promise(resolve => end = resolve));
        routes.release();
        await saving;
        await vi.waitFor(() => expect(summary).toHaveBeenCalled());
        routes.hold();
        vi.spyOn(library, 'saveDraft').mockRejectedValueOnce(Object.assign(new Error('Full'), { name: 'QuotaExceededError' }));
        session.commit(moved(plan, 8.2));
        expect(await session.saved()).toBe(false);
        end();
        await summary.mock.results[0].value;
        expect(session.saveError).toBe('Browser storage is full. Delete routes you do not need, then save again.');
    });

    it('gives an imported route its summary with no draft', async () => {
        const { session, library } = await open();
        const file = new File([JSON.stringify({ format: 'openbikecomputer-plan', version: 1, name: 'Import', trip: plan })], 'import.obcplan');
        await session.importFiles([file]);
        const id = session.plan.id;
        await vi.waitFor(async () => expect((await library.route(id))?.summary).not.toBeNull());
        expect([session.changed, await library.draft(id)]).toEqual([false, undefined]);
    });

    const planFile = () => new File([JSON.stringify({ format: 'openbikecomputer-plan', version: 1, name: 'Import', trip: plan })], 'import.obcplan');
    const gpxFile = (name: string) => new File(['<gpx><trk><trkseg><trkpt lat="48" lon="8"/><trkpt lat="48.01" lon="8.02"/></trkseg></trk></gpx>'], `${name}.gpx`);

    it('loads the core for GPX files alone, and a failed load keeps the open plan and loads again at the next import', async () => {
        const { session, library, id } = await storedRoute();
        session.commit(moved(plan, 8.2));
        await settled(session);
        coreLoads.mockClear();
        await session.importFiles([planFile(), gpxFile('a')]);
        expect([session.libraryError, coreLoads.mock.calls.length]).toEqual(['Import GPX files and plan files separately.', 0]);
        const failure = new TypeError('Failed to fetch');
        const info = vi.spyOn(console, 'info').mockImplementation(() => {});
        coreLoads.mockRejectedValueOnce(failure);
        await session.importFiles([gpxFile('a')]);
        expect([session.libraryError, session.gpxLines, session.plan.id, session.trip, session.busy, info.mock.calls])
            .toEqual(['The GPX reader did not load. Check the connection, then import again.', null, id, moved(plan, 8.2), false, [['Builder core:', failure]]]);
        expect(await draftTrip(library, id)).toEqual(moved(plan, 8.2));
        await session.importFiles([gpxFile('a')]);
        expect([session.libraryError, session.gpxLines?.map(line => line.name), coreLoads.mock.calls.length]).toEqual(['', ['a'], 2]);
        await session.importFiles([planFile()]);
        expect([session.plan.name, coreLoads.mock.calls.length]).toEqual(['Import', 2]);
    });

    it('shows the GPX lines of the latest import alone while the core loads', async () => {
        const { session } = await open();
        const core = initCore();
        let loaded = () => {};
        coreLoads.mockImplementationOnce(() => new Promise(resolve => loaded = () => resolve(core)));
        const first = session.importFiles([gpxFile('first')]);
        await session.importFiles([gpxFile('second')]);
        loaded();
        await first;
        expect(session.gpxLines?.map(line => line.name)).toEqual(['second']);
    });

    it('writes the summary of an import after a rename to the same name before its line arrives', async () => {
        const { session, library } = await open();
        routes.hold();
        await session.importFiles([new File([JSON.stringify({ format: 'openbikecomputer-plan', version: 1, name: 'Import', trip: plan })], 'import.obcplan')]);
        const id = session.plan.id;
        await session.rename(session.plan, 'Import');
        // The page follows the rename after its write.
        await new Promise(resolve => setTimeout(resolve, 20));
        routes.release();
        await vi.waitFor(async () => expect((await library.route(id))?.summary).not.toBeNull());
    });

    it('makes the route changed at Undo across a save, and gives the flags of before back when a save fails', async () => {
        const { session, library, id } = await storedRoute();
        session.commit(moved(plan, 8.2));
        await session.save();
        session.undo();
        await settled(session);
        expect([session.changed, await draftTrip(library, id)]).toEqual([true, plan]);
        session.redo();
        await settled(session);
        expect([session.changed, await library.draft(id)]).toEqual([false, undefined]);

        const full = Object.assign(new Error('Full'), { name: 'QuotaExceededError' });
        vi.spyOn(library, 'saveRoute').mockRejectedValueOnce(full).mockRejectedValueOnce(Object.assign(new Error('Old'), { name: 'OutdatedError' }));
        session.commit(moved(plan, 8.3));
        // A line that arrives later writes the draft, and a write that succeeds ends the error.
        await vi.waitFor(() => expect(session.line).toBeDefined());
        expect(await session.save()).toBe(false);
        expect([session.changed, session.saveError]).toEqual([true, 'Browser storage is full. Delete routes you do not need, then save again.']);
        expect([(await library.route(id))!.trip, await draftTrip(library, id)]).toEqual([moved(plan, 8.2), moved(plan, 8.3)]);
        expect(await session.save()).toBe(false);
        expect([session.saveError, await session.saved()]).toEqual(['The app was updated in another tab. Download the plan file to keep your changes, then reload.', false]);
        session.undo();
        expect(session.changed).toBe(false);
    });

    it('continues the draft of the tab at a reload, for a stored route and a new route, and clears a key that names no draft', async () => {
        const first = await storedRoute(), stored = first.id;
        first.session.commit(moved(plan, 8.2));
        await settled(first.session);
        first.session.close();
        const reloaded = await open(first.factory);
        expect([reloaded.session.plan.id, reloaded.session.trip, reloaded.session.stored, reloaded.session.changed]).toEqual([stored, moved(plan, 8.2), true, true]);
        expect(reloaded.session.undo() && reloaded.session.trip).toEqual(plan);

        expect(await reloaded.session.newPlan()).toBe(true);
        reloaded.session.commit(plan);
        await settled(reloaded.session);
        const fresh = reloaded.session.plan.id;
        reloaded.session.close();
        const again = await open(first.factory);
        expect([again.session.plan.id, again.session.trip, again.session.stored, again.session.changed]).toEqual([fresh, plan, false, true]);
        expect([again.session.undo(), again.session.trip]).toEqual([false, plan]);
        again.session.close();

        await first.library.removeDraft(fresh);
        sessionStorage.setItem('obc-draft', 'gone');
        await first.library.setState('active', stored);
        const cleared = await open(first.factory);
        expect([sessionStorage.getItem('obc-draft'), cleared.session.plan.id, cleared.session.changed]).toEqual([null, stored, false]);
    });

    it('discards the changes as one Undo step, for a stored route and a new route, and Undo writes the draft again', async () => {
        const { session, library, id } = await storedRoute();
        session.commit(moved(plan, 8.2));
        await session.discard();
        await settled(session);
        expect([session.trip, session.changed, await library.draft(id)]).toEqual([plan, false, undefined]);
        session.undo();
        await settled(session);
        expect([session.trip, session.changed, await draftTrip(library, id)]).toEqual([moved(plan, 8.2), true, moved(plan, 8.2)]);

        await session.newPlan();
        session.commit(plan);
        await session.discard();
        await settled(session);
        expect([session.trip.points, session.changed, await library.draft(session.plan.id)]).toEqual([[], false, undefined]);
        expect(session.undo() && session.trip).toEqual(plan);
    });

    it('keeps the changes and the draft at a rename, and the draft of the route that another route replaces', async () => {
        const { session, library, id } = await storedRoute();
        await session.newPlan();
        session.commit(moved(plan, 8.4));
        await session.save('Other');
        const other = session.plan.id;
        await session.open(id);
        session.commit(moved(plan, 8.2));
        await session.rename(session.plan, 'Lake round');
        await vi.waitFor(() => expect(session.plan.name).toBe('Lake round'));
        await settled(session);
        expect([session.changed, await draftTrip(library, id)]).toEqual([true, moved(plan, 8.2)]);
        await session.open(other);
        expect([session.changed, sessionStorage.getItem('obc-draft'), await draftTrip(library, id)]).toEqual([false, null, moved(plan, 8.2)]);
        expect((await library.route(id))!.trip).toEqual(plan);
    });

    it('stores the route that a save started with, and leaves the route that opens during the save as it opened', async () => {
        const { session, library, id } = await storedRoute();
        session.commit(moved(plan, 8.2));
        const saving = session.save();
        expect(await session.newPlan()).toBe(true);
        expect(await saving).toBe(true);
        expect([session.plan.id === id, session.stored, session.trip.points]).toEqual([false, false, []]);
        session.commit(moved(plan, 8.3));
        await session.save('Other');
        expect((await library.route(id))!.trip).toEqual(moved(plan, 8.2));
    });

    it('keeps an edit that the rider makes while a copy is stored in the draft of the copy', async () => {
        const { session, library } = await storedRoute();
        const copying = session.saveCopy('Lake loop (copy)');
        session.commit(moved(plan, 8.2));
        expect(await copying).toBe(true);
        await settled(session);
        expect([session.changed, await draftTrip(library, session.plan.id), sessionStorage.getItem('obc-draft')]).toEqual([true, moved(plan, 8.2), session.plan.id]);
    });

    it('duplicates the stored record of the open route, not its changes', async () => {
        const { session, library } = await storedRoute();
        const stored = session.plan;
        session.commit(moved(plan, 8.2));
        expect(await session.duplicate(stored)).toBe(true);
        expect([session.plan.name, (await library.route(session.plan.id))!.trip]).toEqual(['Lake loop (copy)', plan]);
    });

    it('enables Save for a new route with points and a stored route with changes, and a line or a place name on a clean step changes nothing', async () => {
        const routed = globalThis.fetch;
        vi.stubGlobal('fetch', (url: string, init: RequestInit) => url.endsWith('/reverse')
            ? Promise.resolve({ ok: true, json: async () => ({ label: 'Dorfstraße 12' }) }) : routed(url, init));
        const { session, library } = await open();
        const state = () => [session.stored, session.changed, session.canSave];
        expect(state()).toEqual([false, false, false]);
        session.commit(plan);
        expect(state()).toEqual([false, true, true]);
        await session.save('Lake loop');
        expect(state()).toEqual([true, false, false]);
        session.commit(moved(plan, 8.2));
        expect(state()).toEqual([true, true, true]);
        const visit = { ...point('visit', 'waypoint', [8.05, 48.02]), autoLabel: true, label: 'Waypoint 1' };
        const named: Trip = { ...plan, points: [...plan.points, visit], routeOrder: ['visit'] };
        await library.saveRoute({ ...session.plan, id: 'named', name: 'Named', trip: named });
        const drafts = vi.spyOn(library, 'saveDraft');
        expect(await session.open('named')).toBe(true);
        await session.nameVisit(visit);
        await vi.waitFor(() => expect(session.line).toBeDefined());
        expect([session.trip.points.at(-1)!.label, state(), drafts.mock.calls.length]).toEqual(['Dorfstraße 12', [true, false, false], 0]);
    });

    it('names a numbered visit after the mapped place it is on before an address, and numbers it again when it moves off', async () => {
        const { session } = await open();
        const visit = { ...point('visit', 'waypoint', [8.05, 48.02]), autoLabel: true as const, label: 'Waypoint 1' };
        session.commit({ ...plan, points: [...plan.points, visit], routeOrder: ['visit'] });
        vi.mocked(placeAt).mockResolvedValueOnce({ id: 'n7', kind: 'place', placeKind: 'restaurant', label: 'Krone', coordinate: [8.05, 48.02], description: '' });
        await session.nameVisit(visit);
        expect(session.trip.points.at(-1)).toMatchObject({ label: 'Krone', placeId: 'n7', placeKind: 'restaurant', autoLabel: true });
        session.movePoint('visit', [8.06, 48.02]);
        expect(session.trip.points.at(-1)).toMatchObject({ label: 'Waypoint 1', placeId: undefined, autoLabel: true });
    });

    it('shows a save that fails while the rider asks for another route: the route stays open and changed, with the error', async () => {
        const { session, library, id } = await storedRoute();
        session.commit(moved(plan, 8.2));
        let fail!: (error: Error) => void;
        vi.spyOn(library, 'saveRoute').mockImplementationOnce(() => new Promise((_, reject) => fail = reject));
        const saving = session.save();
        // The question before another route reads `changed` after the save in flight.
        const asked = session.whenSaved().then(() => [session.plan.id, session.trip, session.changed, session.saveError]);
        await vi.waitFor(() => expect(fail).toBeDefined());
        fail(Object.assign(new Error('Full'), { name: 'QuotaExceededError' }));
        expect(await asked).toEqual([id, moved(plan, 8.2), true, 'Browser storage is full. Delete routes you do not need, then save again.']);
        expect(await saving).toBe(false);
    });

    it('discards the changes after a save in flight to the state that the save stored', async () => {
        const { session, library } = await storedRoute();
        session.commit(moved(plan, 8.2));
        const saving = session.save();
        session.commit(moved(plan, 8.3));
        await session.discard();
        expect(await saving).toBe(true);
        expect([session.trip, session.changed, (await library.route(session.plan.id))!.trip]).toEqual([moved(plan, 8.2), false, moved(plan, 8.2)]);
    });

    it('gives the clean flag back to the step that was clean when a save fails while an edit drops the oldest Undo step', async () => {
        const { session, library } = await open();
        for (let i = 0; i < 52; i++) session.commit(moved(plan, 8.1 + i / 1000));
        await session.save('Lake loop');
        const saved = session.trip;
        session.commit(moved(plan, 8.3));
        let fail!: (error: Error) => void;
        vi.spyOn(library, 'saveRoute').mockImplementationOnce(() => new Promise((_, reject) => fail = reject));
        const saving = session.save();
        session.commit(moved(plan, 8.4));
        await vi.waitFor(() => expect(fail).toBeDefined());
        fail(new Error('Full'));
        expect(await saving).toBe(false);
        session.undo();
        expect([session.trip, session.changed]).toEqual([moved(plan, 8.3), true]);
        session.undo();
        expect([session.trip, session.changed]).toEqual([saved, false]);
    });

    it('reports no discard when a queued save already stored the open step', async () => {
        const { session } = await storedRoute();
        session.commit(moved(plan, 8.2));
        void session.save();
        session.commit(moved(plan, 8.3));
        const queued = session.save();
        expect([await session.discard(), session.trip, await queued]).toEqual([false, moved(plan, 8.3), true]);
    });

    it('leaves each step changed when the step that was clean before a failed save is gone from the history', async () => {
        const { session, library } = await open();
        session.commit(plan);
        session.commit(moved(plan, 8.2));
        await session.save('Lake loop');
        session.undo();
        let fail!: (error: Error) => void;
        vi.spyOn(library, 'saveRoute').mockImplementationOnce(() => new Promise((_, reject) => fail = reject));
        const saving = session.save();
        session.commit(moved(plan, 8.3));
        await vi.waitFor(() => expect(fail).toBeDefined());
        fail(new Error('Full'));
        expect(await saving).toBe(false);
        expect([session.changed, session.canSave, (await library.route(session.plan.id))!.trip]).toEqual([true, true, moved(plan, 8.2)]);
        session.undo();
        expect(session.changed).toBe(true);
    });

    it('deletes the draft when a save fails after an Undo back to the stored step', async () => {
        const { session, library, id } = await storedRoute();
        session.commit(moved(plan, 8.2));
        let fail!: (error: Error) => void;
        vi.spyOn(library, 'saveRoute').mockImplementationOnce(() => new Promise((_, reject) => fail = reject));
        const saving = session.save();
        session.undo();
        await settled(session);
        await vi.waitFor(() => expect(fail).toBeDefined());
        fail(Object.assign(new Error('Full'), { name: 'QuotaExceededError' }));
        expect(await saving).toBe(false);
        await settled(session);
        expect([session.changed, await library.draft(id), sessionStorage.getItem('obc-draft'), session.saveError])
            .toEqual([false, undefined, null, 'Browser storage is full. Delete routes you do not need, then save again.']);
    });

    it('writes the draft again when a save fails after an Undo and a Redo deleted it', async () => {
        const { session, library, id } = await storedRoute();
        session.commit(moved(plan, 8.2));
        let fail!: (error: Error) => void;
        vi.spyOn(library, 'saveRoute').mockImplementationOnce(() => new Promise((_, reject) => fail = reject));
        const saving = session.save();
        session.undo();
        session.redo();
        await settled(session);
        await vi.waitFor(() => expect(fail).toBeDefined());
        fail(Object.assign(new Error('Full'), { name: 'QuotaExceededError' }));
        expect(await saving).toBe(false);
        await settled(session);
        expect([session.changed, await draftTrip(library, id), sessionStorage.getItem('obc-draft'), session.saveError])
            .toEqual([true, moved(plan, 8.2), id, 'Browser storage is full. Delete routes you do not need, then save again.']);
    });

    it('stores a copy as a new route with one clean step, and leaves the first route as it was stored', async () => {
        const { session, library } = await storedRoute();
        const first = session.plan.id;
        session.commit(moved(plan, 8.2));
        await settled(session);
        expect(await session.saveCopy('Lake loop (copy)')).toBe(true);
        await settled(session);
        const copy = session.plan.id;
        expect([copy !== first, session.stored, session.changed, session.plan.name]).toEqual([true, true, false, 'Lake loop (copy)']);
        expect([(await library.route(first))!.trip, (await library.route(copy))!.trip, await library.draft(first)]).toEqual([plan, moved(plan, 8.2), undefined]);
        session.undo();
        expect(session.changed).toBe(true);
        session.redo();
        session.undo(); session.undo();
        expect([session.trip.points, session.changed]).toEqual([[], true]);
    });

    /** A stored route "Lake loop" with the draft `moved(plan, 8.2)` that a closed tab wrote, and a new tab. */
    async function returned() {
        const first = await storedRoute();
        first.session.commit(moved(plan, 8.2));
        await settled(first.session);
        first.session.close();
        tab();
        return { ...await open(first.factory), id: first.id };
    }

    it('opens a stored route with the draft of a closed tab as one Undo step over it, at the start and at "Open"', async () => {
        const { session, library, id } = await returned();
        expect([session.plan.id, session.trip, session.changed, sessionStorage.getItem('obc-draft')]).toEqual([id, moved(plan, 8.2), true, id]);
        expect(session.undo() && session.trip).toEqual(plan);
        await settled(session);
        expect(await library.draft(id)).toBeUndefined();
        session.redo();
        await settled(session);
        await session.newPlan();
        await session.open(id);
        expect([session.trip, session.changed]).toEqual([moved(plan, 8.2), true]);
    });

    it('continues the newest draft of a route that is not stored before the active route, and "New route" opens an empty plan', async () => {
        const library = new Library(new IDBFactory());
        for (const [id, updatedAt] of [['a', 1], ['b', 2], ['c', 3]] as const) await library.saveDraft({ id, updatedAt, trip: moved(plan, 8 + updatedAt / 10) });
        await library.saveRoute({ ...newPlan(plan, 'Stored'), id: 'stored' });
        await library.saveDraft({ id: 'stored', updatedAt: 4, trip: moved(plan, 8.4) });
        await library.saveDraft({ id: 'unreadable', updatedAt: 5, trip: {} });
        await library.setState('active', 'stored');
        const session = new PlanSession();
        await session.start(library);
        // A route that is not stored has nothing under its draft, so Ctrl+Z cannot delete it.
        expect([session.plan.id, session.stored, session.trip, session.changed, session.canUndo, sessionStorage.getItem('obc-draft')])
            .toEqual(['c', false, moved(plan, 8.3), true, false, 'c']);
        await session.newPlan();
        expect([session.trip.points, session.changed, await draftTrip(library, 'c')]).toEqual([[], false, moved(plan, 8.3)]);
    });

    it('leaves the drafts that another open tab writes, and continues them once that tab closes', async () => {
        const factory = new IDBFactory();
        tab();
        const c = await open(factory);
        c.session.commit(moved(plan, 8.3));
        await settled(c.session);
        const fresh = c.session.plan.id;
        tab();
        const b = await open(factory);
        expect(b.session.trip.points).toEqual([]);
        b.session.commit(plan);
        await b.session.save('Lake loop');
        const stored = b.session.plan.id;
        b.session.commit(moved(plan, 8.2));
        await settled(b.session);
        tab();
        const a = await open(factory);
        expect([a.session.plan.id, a.session.trip, a.session.changed]).toEqual([stored, plan, false]);
        await a.session.newPlan();
        await a.session.open(stored);
        expect([a.session.trip, a.session.changed]).toEqual([plan, false]);
        b.session.close();
        c.session.close();
        tab();
        const later = await open(factory);
        expect([later.session.plan.id, later.session.trip]).toEqual([fresh, moved(plan, 8.3)]);
        await later.session.open(stored);
        expect(later.session.trip).toEqual(moved(plan, 8.2));
    });
});
