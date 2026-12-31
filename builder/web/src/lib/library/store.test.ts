import { IDBDatabase, IDBFactory, IDBTransaction } from 'fake-indexeddb';
import { describe, expect, it, vi } from 'vitest';
import type { PhotoRecord, RideRecord, RouteRecord, RouteSummary } from './records';
import { Library } from './store';
import { summarize } from './summary';

const route = (id: string): RouteRecord => ({ id, name: id, updatedAt: 1, summary: null, trip: { points: [] } });

const ride = (key: string, device?: string): RideRecord => ({
    key, name: key, source: device ? 'device' : 'file', format: 'gpx', maxHr: 180, ftp: null, ...device && { device },
    summary: summarize([[8, 47, 400], [8.01, 47, 420]], { lengthM: 760, climbM: 20, seconds: 300, movingS: 280, start: 1_700_000_000, bike: 'gravel' }),
});

const photo = (id: string, key: string): PhotoRecord => ({ id, ride: key, time: 1, image: new Blob([`copy of ${id}`]), small: new Blob(['small']) });

describe('library store', () => {
    it('saves routes in order, lets the later save of two tabs win, and deletes the draft and the active pointer with the route', async () => {
        const factory = new IDBFactory(), first = new Library(factory), second = new Library(factory);
        const saved = await first.saveRoute(route('a'));
        await first.setState('active', saved.id);
        await Promise.all([first.saveRoute({ ...saved, updatedAt: 2 }), first.saveRoute({ ...saved, updatedAt: 3 })]);
        expect((await first.routes())[0]).toMatchObject({ updatedAt: 3 });
        await second.saveRoute({ ...saved, updatedAt: 4, trip: { points: [], later: true } });
        expect(await first.route('a')).toMatchObject({ updatedAt: 4, trip: { later: true } });
        await first.saveDraft({ id: 'a', updatedAt: 5, trip: { points: [] } });
        await second.removeRoute('a');
        expect([await first.routes(), await first.draft('a'), await first.state('active')]).toEqual([[], undefined, null]);
        await first.close(); await second.close();
    });

    it('adds a route only when its id is not stored', async () => {
        const library = new Library(new IDBFactory());
        expect(await library.addRoute(route('file-a'))).toBe(true);
        expect(await library.addRoute({ ...route('file-a'), name: 'Other' })).toBe(false);
        expect((await library.routes()).map(r => r.name)).toEqual(['file-a']);
        await library.close();
    });

    it('keeps the route and the ride of the trainer as they are now, in a library of its own', async () => {
        const factory = new IDBFactory(), library = new Library(factory), trainer = new Library(factory, 'trainer');
        await library.saveRoute(route('a'));
        await trainer.keepRoute({ ...route('a'), name: 'Lake loop' });
        await trainer.keepRoute({ ...route('a'), name: 'Pass', updatedAt: 0 });
        await trainer.keepRide(ride('20260920T093000Z'), new Blob(['first minute']));
        await trainer.keepRide({ ...ride('20260920T093000Z'), name: 'Pass' }, new Blob(['two minutes']));
        expect([(await trainer.routes()).map(r => r.name), (await trainer.rides()).map(r => r.name), await (await trainer.rideFile('20260920T093000Z'))!.text()]).toEqual([['Pass'], ['Pass'], 'two minutes']);
        expect([(await library.routes()).map(r => r.name), await library.rides()]).toEqual([['a'], []]);
        await library.close(); await trainer.close();
    });

    it('keeps a rename over a save that was queued before it, and saves a route again that another tab deleted', async () => {
        const library = new Library(new IDBFactory()), saved = await library.saveRoute(route('a'));
        const [renamed, later] = await Promise.all([library.renameRoute('a', 'Lake loop'), library.saveRoute({ ...saved, updatedAt: 5 })]);
        expect(renamed).toMatchObject({ name: 'Lake loop' });
        expect(later).toMatchObject({ name: 'Lake loop', updatedAt: 5 });
        await expect(library.renameRoute('gone', 'x')).rejects.toThrow('not in the library');
        await library.removeRoute('a');
        expect(await library.saveRoute({ ...saved, updatedAt: 6 })).toMatchObject({ name: 'a', updatedAt: 6 });
        await library.close();
    });

    it('keeps a draft for each route, deletes it at a save, and writes only the summary of a stored route', async () => {
        const library = new Library(new IDBFactory()), heard: string[] = [];
        const draft = (id: string) => ({ id, updatedAt: 1, trip: { points: [id] } });
        await library.saveDraft(draft('new-1'));
        await library.saveDraft(draft('new-2'));
        expect([await library.draft('new-1'), await library.draft('new-2')]).toEqual([draft('new-1'), draft('new-2')]);
        await library.saveRoute(route('new-1'));
        expect([await library.draft('new-1'), await library.draft('new-2')]).toEqual([undefined, draft('new-2')]);
        await library.removeDraft('new-2');
        expect(await library.draft('new-2')).toBeUndefined();

        library.onChange((store, key) => heard.push(`${store}:${key}`));
        const summary = summarize<RouteSummary>([[8, 47, 400], [8.01, 47, 420]], { lengthM: 760, climbM: 20, seconds: 300, days: 1, bike: 'gravel' });
        // A summary made for another trip of the route is not written.
        await library.setSummary('new-1', summary, { points: ['other'] });
        expect((await library.route('new-1'))!.summary).toBeNull();
        await library.setSummary('new-1', summary, { points: [] });
        await library.setSummary('gone', summary, { points: [] });
        expect(await library.route('new-1')).toEqual({ ...route('new-1'), summary });
        expect([heard, await library.route('gone')]).toEqual([['routes:new-1'], undefined]);
        await library.close();
    });

    it('changes a state value in one transaction, and a removed route stops waiting and leaves the device', async () => {
        const library = new Library(new IDBFactory()), heard: string[] = [];
        library.onChange((store, key) => heard.push(`${store}:${key}`));
        await library.saveRoute(route('a'));
        const add = (id: string) => library.changeState('waiting', ids => [...ids ?? [], id]);
        await Promise.all([add('a'), add('b')]);
        expect(await library.state('waiting')).toEqual(['a', 'b']);
        await library.removeRoute('a');
        expect(await library.state('waiting')).toEqual(['b']);
        expect(heard).toEqual(['routes:a', 'state:waiting', 'state:waiting', 'routes:a', 'state:waiting']);
        // Only a route on the device has to leave it.
        expect(await library.state('leaving')).toBeUndefined();
        await library.saveRoute(route('c'));
        await library.setState('sent', { c: { key: 'k', card: '1', days: ['7'], crcs: [0], gone: [], trips: [], tripKeys: [] } });
        await library.removeRoute('c');
        expect(await library.state('leaving')).toEqual(['c']);
        await library.close();
    });

    it('puts a deleted route back with its draft and its cover, at its place among the waiting routes and off the device again', async () => {
        const library = new Library(new IDBFactory()), heard: string[] = [];
        const draft = { id: 'a', updatedAt: 2, trip: { points: ['draft'] } }, cover = { id: 'a', lineKey: 'k', state: 'none' as const, tries: 0 };
        await library.saveRoute(route('a'));
        await library.saveDraft(draft);
        await library.saveCover(cover);
        await library.setState('waiting', ['b', 'a', 'c']);
        await library.setState('sent', { a: { key: 'k', card: '1', days: ['7'], crcs: [0], gone: [], trips: [], tripKeys: [] } });
        await library.setState('active', 'a');
        const undo = await library.removeRoute('a');
        expect([await library.state('waiting'), await library.state('leaving'), await library.cover('a')]).toEqual([['b', 'c'], ['a'], undefined]);
        // A change after the delete stays.
        await library.changeState('waiting', ids => [...ids ?? [], 'd']);
        library.onChange((store, key) => heard.push(`${store}:${key}`));
        await undo();
        expect([await library.route('a'), await library.draft('a'), await library.cover('a')]).toEqual([route('a'), draft, cover]);
        expect([await library.state('waiting'), await library.state('leaving'), await library.state('active')]).toEqual([['b', 'a', 'c', 'd'], [], null]);
        expect(heard).toContain('routes:a');
        await library.close();
    });

    it('puts a deleted ride back with its file, its cover and its photos in their order, and takes its key out of the deleted rides', async () => {
        const library = new Library(new IDBFactory()), key = '20260801T070000Z', cover = { id: key, lineKey: 'k', state: 'none' as const, tries: 0 };
        await library.addRide(ride(key, '1:5'), new Blob(['ride']));
        for (const id of ['p1', 'p2']) await library.addPhoto(photo(id, key));
        await library.setCardPhoto(key, 'p2');
        await library.saveCover(cover);
        const undo = await library.removeRide(key);
        expect([await library.photoIds(), await library.state('deleted')]).toEqual([[], [{ key, device: '1:5' }]]);
        await undo();
        expect(await library.ride(key)).toEqual({ ...ride(key, '1:5'), photo: 'p2' });
        expect([await (await library.rideFile(key))!.text(), await library.cover(key), await library.state('deleted')]).toEqual(['ride', cover, []]);
        expect(await Promise.all((await library.photos(key)).map(async p => [p.id, await p.image.text()]))).toEqual([['p1', 'copy of p1'], ['p2', 'copy of p2']]);
        await library.close();
    });

    it('counts only readable rides across upgrade, replacement, delete, Undo and restore', async () => {
        const factory = new IDBFactory(), first = '20260801T070000Z', second = '20260802T070000Z';
        await new Promise<void>((resolve, reject) => {
            const open = factory.open('obc-library', 4);
            open.onupgradeneeded = () => {
                const rides = open.result.createObjectStore('rides', { keyPath: 'key' });
                rides.put(ride(first));
                rides.put({ key: second });
            };
            open.onsuccess = () => { open.result.close(); resolve(); };
            open.onerror = () => reject(open.error);
        });
        const library = new Library(factory);
        expect(await library.rideCount()).toBe(1);
        expect(await library.rides()).toEqual([ride(first)]);
        await library.saveRide(ride(second));
        expect(await library.rideCount()).toBe(2);
        const undo = await library.removeRide(first);
        expect(await library.rideCount()).toBe(1);
        await undo();
        expect(await library.rideCount()).toBe(2);
        const restored = new Library(new IDBFactory());
        await restored.merge(await library.contents());
        expect(await restored.rideCount()).toBe(2);
        await library.close();
        await restored.close();
    });

    it('adds a ride once, and refuses a stored or a deleted key but keeps its device id', async () => {
        const library = new Library(new IDBFactory()), file = new Blob(['ride']);
        expect(await library.addRide(ride('20260801T070000Z'), file)).toBe(true);
        expect(await library.addRide(ride('20260801T070000Z', '1:5'), new Blob(['other']))).toBe(false);
        expect(await (await library.rideFile('20260801T070000Z'))!.text()).toBe('ride');
        expect((await library.ride('20260801T070000Z'))!.device).toBe('1:5');

        expect(await library.addRide(ride('20260802T070000Z'), file)).toBe(true);
        await library.removeRide('20260802T070000Z');
        expect(await library.addRide(ride('20260802T070000Z', '1:6'), file)).toBe(false);
        expect(await library.ride('20260802T070000Z')).toBeUndefined();
        expect(await library.state('deleted')).toEqual([{ key: '20260802T070000Z', device: '1:6' }]);
        expect(await library.deviceRides()).toEqual(new Set(['1:5', '1:6']));
        await library.close();
    });

    it('creates each transaction at the call and asks for the commit of a draft, so the writes of a draft run in call order', async () => {
        const library = new Library(new IDBFactory()), draft = (updatedAt: number) => ({ id: 'a', updatedAt, trip: { points: [] } });
        await library.saveDraft(draft(1));
        const created = vi.spyOn(IDBDatabase.prototype, 'transaction'), committed = vi.spyOn(IDBTransaction.prototype, 'commit');
        const writes = [library.addRide(ride('20260801T070000Z'), new Blob(['ride'])), library.saveDraft(draft(2)), library.removeDraft('a'), library.saveDraft(draft(3))];
        // Only microtasks ran: a page that closes now has handled no event since the calls.
        await Promise.resolve();
        expect([created.mock.calls.map(([stores]) => stores), committed.mock.calls.length])
            .toEqual([[['rides', 'ride-files', 'state', 'ride-keys'], ['drafts'], ['drafts'], ['drafts']], 3]);
        vi.restoreAllMocks();
        const read = library.draft('a');
        await Promise.all(writes);
        expect(await read).toEqual(draft(3));
        await library.removeDraft('a');
        expect(await library.draft('a')).toBeUndefined();
        await library.close();
    });

    it('clears all stores after the writes before it, and then refuses each write', async () => {
        const factory = new IDBFactory(), library = new Library(factory);
        await library.saveRoute(route('a'));
        await library.addRide(ride('20260801T070000Z'), new Blob(['ride']));
        await library.saveCover({ id: 'a', lineKey: 'k', state: 'none', tries: 0 });
        await library.setState('active', 'a');
        const before = library.saveRoute(route('b')), cleared = library.clear(), after = library.saveRoute(route('c'));
        await expect(after).rejects.toThrow('deleted');
        await cleared;
        await expect(before).resolves.toMatchObject({ id: 'b' });
        await expect(library.saveRoute(route('c'))).rejects.toThrow('deleted');
        // "Delete all" clears two libraries, and runs again for both when one of them failed.
        await library.clear();
        const fresh = new Library(factory), contents = await fresh.contents();
        expect([contents.routes, contents.rides, contents.files.size, contents.state, await fresh.cover('a')])
            .toEqual([[], [], 0, {}, undefined]);
        await library.close(); await fresh.close();
    });

    it('fails each call with one plain sentence after another tab upgrades the database', async () => {
        const factory = new IDBFactory(), library = new Library(factory);
        await library.saveRoute(route('a'));
        await new Promise<void>((resolve, reject) => {
            const request = factory.open('obc-library', 7);
            request.onsuccess = () => { request.result.close(); resolve(); };
            request.onerror = request.onblocked = () => reject(new Error('The upgrade did not run.'));
        });
        await expect(library.routes()).rejects.toThrow('The app was updated in another tab. Reload the page.');
        for (const write of [library.saveRoute(route('b')), library.saveDraft({ id: 'b', updatedAt: 1, trip: {} }), library.removeDraft('a'), library.renameRoute('a', 'b')])
            await expect(write).rejects.toMatchObject({ name: 'OutdatedError' });
    });

    it('adds a photo one time and only to a stored ride, and removes the photos of a ride with the ride', async () => {
        const library = new Library(new IDBFactory()), [first, second] = ['20260801T070000Z', '20260802T070000Z'];
        await library.addRide(ride(first), new Blob(['ride']));
        await library.addRide(ride(second), new Blob(['ride']));
        expect(await library.addPhoto(photo('p1', first))).toBe(true);
        expect(await library.addPhoto({ ...photo('p1', first), time: 5 })).toBe(false);
        expect(await library.addPhoto(photo('p2', '20260809T070000Z'))).toBe(false);
        await library.addPhoto(photo('p3', first));
        await library.addPhoto(photo('p4', second));
        await library.removePhoto('p3');
        expect((await library.photos(first)).map(p => [p.id, p.time])).toEqual([['p1', 1]]);
        expect(await (await library.photo('p1'))!.image.text()).toBe('copy of p1');
        await library.removeRide(first);
        expect(await library.photoIds()).toEqual(['p4']);
        await library.close();
    });

    it('gives the cards of a ride a photo, and the cover again after a second choice or after "Remove" of that photo', async () => {
        const library = new Library(new IDBFactory()), key = '20260801T070000Z';
        await library.addRide(ride(key), new Blob(['ride']));
        await library.addPhoto(photo('p1', key));
        await library.addPhoto(photo('p2', key));
        await library.setCardPhoto(key, 'p1');
        expect((await library.ride(key))!.photo).toBe('p1');
        await library.setCardPhoto(key, null);
        expect(await library.ride(key)).not.toHaveProperty('photo');
        await library.setCardPhoto(key, 'p2');
        await library.removePhoto('p1');
        expect((await library.ride(key))!.photo).toBe('p2');
        await library.removePhoto('p2');
        expect(await library.ride(key)).toEqual(ride(key));
        await library.close();
    });
});
