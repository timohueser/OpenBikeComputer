import { IDBFactory, IDBObjectStore } from 'fake-indexeddb';
import { afterEach, expect, it, vi } from 'vitest';
import { Library } from './store';
import { sentKey } from './summary';

const trip = { days: 1, routeOrder: [], points: [
    { id: 'a', kind: 'start', coordinate: [8, 48], label: 'Lake' },
    { id: 'b', kind: 'finish', coordinate: [8, 49], label: 'Hill', leg: 'drawn', drawn: [[8, 48.5, 400]] },
] };
const route = { id: 'r', name: '', updatedAt: 1, summary: null, trip };
const summary = { line: [8, 48, 8, 49], bounds: [8, 48, 8, 49] as [number, number, number, number], heights: [400, 500],
    days: 1, lengthM: 111000, climbM: 100, highestM: 500, seconds: 4000, bike: 'road' as const };
const row = { id: 'r', name: 'Lake → Hill', updatedAt: 1, summary: null, plan: true, sentKey: sentKey(route) };

afterEach(() => vi.restoreAllMocks());

it('projects only committed data, including a late summary, a queued save, Undo and restore', async () => {
    const library = new Library(new IDBFactory());
    expect(await library.addRoute(route)).toBe(true);
    expect(await library.addRoute({ ...route, name: 'Duplicate' })).toBe(false);
    expect(await library.routeList()).toEqual({ routes: [row], unreadable: [] });
    await library.setSummary('r', summary, trip);
    await library.setSummary('r', { ...summary, days: 2 }, {});
    expect(await library.coverItem('r')).toEqual({ ...row, summary });
    const [, saved] = await Promise.all([library.renameRoute('r', 'Tour'), library.saveRoute({ ...route, summary, updatedAt: 2 })]);
    const next = { ...row, summary, updatedAt: 2, name: 'Tour', sentKey: sentKey(saved) };
    expect(await library.coverItem('r')).toEqual(next);
    const undo = await library.removeRoute('r');
    expect(await library.routeList()).toEqual({ routes: [], unreadable: [] });
    expect(await library.coverItem('r')).toBeUndefined();
    await undo();
    const contents = await library.contents();
    expect(contents.routes).toEqual([saved]);
    const restored = new Library(new IDBFactory());
    expect((await restored.merge(contents)).routes).toBe(1);
    expect((await restored.merge({ ...contents, routes: [route] })).routes).toBe(0);
    expect((await restored.routeList()).routes).toEqual([next]);
    expect(await restored.route('r')).toEqual(saved);
});

it('rolls back the route and keeps the draft if writing the list fails', async () => {
    const library = new Library(new IDBFactory());
    await library.saveRoute(route);
    const draft = { id: 'r', updatedAt: 3, trip };
    await library.saveDraft(draft);
    const put = IDBObjectStore.prototype.put;
    vi.spyOn(IDBObjectStore.prototype, 'put').mockImplementation(function (this: IDBObjectStore, ...args) {
        if (this.name === 'route-list') throw new Error('full');
        return put.apply(this, args);
    });
    await expect(library.saveRoute({ ...route, summary })).rejects.toThrow('full');
    expect(await library.route('r')).toEqual(route);
    expect(await library.coverItem('r')).toEqual(row);
    expect(await library.draft('r')).toEqual(draft);
});

it('retries an interrupted upgrade without losing malformed records or mistaking a missing listing for a bad plan', async () => {
    const factory = new IDBFactory();
    await new Promise<void>(resolve => {
        const open = factory.open('obc-library', 4);
        open.onupgradeneeded = () => {
            const routes = open.result.createObjectStore('routes', { keyPath: 'id' });
            routes.put(route);
            routes.put({ id: 'bad' });
            routes.put({ ...route, id: 'invalid', trip: {} });
            routes.put({ ...route, id: 'sparse', trip: { ...trip, points: [, ...trip.points] } });
        };
        open.onsuccess = () => { open.result.close(); resolve(); };
    });
    const library = new Library(factory);
    vi.spyOn(IDBObjectStore.prototype, 'put').mockImplementationOnce(function (this: IDBObjectStore) {
        this.transaction.abort();
        throw new Error('interrupted');
    });
    await expect(library.routeList()).rejects.toMatchObject({ name: 'AbortError' });
    const list = await library.routeList();
    expect(list.unreadable).toEqual(['bad', 'invalid', 'sparse']);
    expect(list.routes).toEqual([expect.objectContaining({ id: 'invalid', plan: false }), row, expect.objectContaining({ id: 'sparse', plan: false })]);
    await new Promise<void>(resolve => {
        const open = factory.open('obc-library');
        open.onsuccess = () => {
            const tx = open.result.transaction('route-list', 'readwrite');
            tx.objectStore('route-list').delete('r');
            tx.oncomplete = () => { open.result.close(); resolve(); };
        };
    });
    expect(await library.routeList()).toEqual(list);
    expect(await library.coverItem('r')).toEqual(row);
    await expect(library.removeRoute('r', true)).rejects.toThrow('has changed');
    expect(await library.route('r')).toEqual(route);
    await expect(library.route('bad')).rejects.toThrow('cannot be read');
});
