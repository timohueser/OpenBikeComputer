/** Keeps the routes, the rides, their source files, their photos, the covers and the library state in the browser database `obc-library`. */
import { isDraftRecord, isRideRecord, isRouteRecord, stateChecks, type CoverRecord, type DraftRecord, type LibraryState, type PhotoRecord, type RideRecord, type RouteListing, type RouteRecord, type RouteSummary } from './records';
import { indexRoutes, listing, putRoute } from './route-list';

export type StoreName = 'route-list' | 'routes' | 'drafts' | 'rides' | 'ride-keys' | 'ride-files' | 'covers' | 'state' | 'photos';

/** All records of the library except the covers and the photos: the content of a backup with no photos. */
export interface Contents {
    routes: RouteRecord[];
    rides: RideRecord[];
    /** The source file of each ride, by ride key. */
    files: Map<string, Blob>;
    state: Partial<LibraryState>;
}

type Fail = (error: unknown) => void;
type Changed = (store: StoreName, key: string, external?: boolean) => void;
/** A record that a delete took, with its store and its key. */
type Taken = [store: StoreName, key: string, value: unknown];
/** The Undo of a delete. It is held in memory only: nothing of a deleted record stays in the library. */
export type Restore = () => Promise<void>;

/** The error of each call after a newer app in another tab upgraded the database. */
export const OUTDATED = 'OutdatedError';
const STORES: StoreName[] = ['route-list', 'routes', 'drafts', 'rides', 'ride-keys', 'ride-files', 'covers', 'state', 'photos'];
/** The field of a record that is its key. The other stores get the key with each write. */
const KEYS: Partial<Record<StoreName, string>> = { routes: 'id', drafts: 'id', rides: 'key', covers: 'id', photos: 'id' };

/** The tab counts the same records as rides(), including after an upgrade with unreadable rides. */
function indexRide(tx: IDBTransaction, key: IDBValidKey, record: unknown) {
    const keys = tx.objectStore('ride-keys');
    if (isRideRecord(record)) keys.put(null, key);
    else keys.delete(key);
}

function putRide(tx: IDBTransaction, record: unknown) {
    tx.objectStore('rides').put(record);
    indexRide(tx, (record as RideRecord).key, record);
}

/** Deletes the record `key` of each of `stores` in `tx`, and gives the records that were there. */
function take(tx: IDBTransaction, stores: StoreName[], key: string): Taken[] {
    const taken: Taken[] = [];
    for (const name of stores) {
        const store = tx.objectStore(name), record = store.get(key);
        record.onsuccess = () => { if (record.result !== undefined) taken.push([name, key, record.result]); };
        store.delete(key);
    }
    return taken;
}

/** Writes `change` of the state list `key` in `tx`; a missing list is empty. */
function changeList<K extends 'waiting' | 'leaving' | 'deleted'>(tx: IDBTransaction, key: K, change: (list: LibraryState[K]) => LibraryState[K], changed: Changed) {
    const state = tx.objectStore('state'), request = state.get(key);
    request.onsuccess = () => {
        state.put(change((stateChecks[key](request.result) ? request.result : []) as LibraryState[K]), key);
        changed('state', key);
    };
}

/** With the database open, each call creates its transaction before the page handles another event, and IndexedDB runs
 * the transactions that share a store in the order of their creation. So the writes of a tab to one store run in the
 * order of their calls, a read sees each write called before it, and no write waits in the page when the page closes.
 * Between tabs, the later write wins. */
export class Library {
    private database?: Promise<IDBDatabase>;
    private listeners = new Set<Changed>();
    private channel?: BroadcastChannel;
    private written = false;
    private cleared = false;
    /** Another tab changed the version of the database; each later call fails. */
    private outdated = false;

    /** Without `factory`, `open` reads `indexedDB`, so a browser that blocks storage gives a rejected promise. Libraries
     * with another `name` share no record. */
    constructor(private factory?: IDBFactory, private readonly name = 'obc-library') {
        // Storage may be blocked. Notifications carry keys only, never rider data.
        try { if (!factory) this.channel = new BroadcastChannel(name); } catch { /* local changes only */ }
    }

    private open(): Promise<IDBDatabase> {
        if (this.outdated) return Promise.reject(Object.assign(new Error('The app was updated in another tab. Reload the page.'), { name: OUTDATED }));
        return this.database ??= new Promise<IDBDatabase>((resolve, reject) => {
            const request = (this.factory ?? indexedDB).open(this.name, 6);
            // A database of an earlier version keeps the records of each store that is still in `STORES`.
            request.onupgradeneeded = event => {
                const db = request.result;
                for (const name of [...db.objectStoreNames]) if (!STORES.includes(name as StoreName)) db.deleteObjectStore(name);
                for (const name of STORES) {
                    if (db.objectStoreNames.contains(name)) continue;
                    const store = db.createObjectStore(name, KEYS[name] ? { keyPath: KEYS[name] } : undefined);
                    if (name === 'photos') store.createIndex('ride', 'ride');
                }
                if (!event.oldVersion) return;
                const tx = request.transaction!;
                if (event.oldVersion < 5) indexRoutes(tx);
                const rides = tx.objectStore('rides').openCursor();
                rides.onsuccess = () => {
                    const row = rides.result;
                    if (!row) return;
                    indexRide(tx, row.primaryKey, row.value);
                    row.continue();
                };
            };
            request.onsuccess = () => {
                const db = request.result;
                // A newer app in another tab upgrades the database: this tab lets it, and its code no longer fits
                // the database.
                db.onversionchange = () => { db.close(); this.outdated = true; };
                resolve(db);
            };
            request.onerror = () => reject(request.error);
            request.onblocked = () => reject(new Error('Close other tabs of the app and try again.'));
        }).catch(error => { this.database = undefined; throw error; });
    }

    /** Runs `work` in one transaction and resolves with the value of the function it returns, after the commit. */
    private async run<T>(stores: StoreName[], mode: IDBTransactionMode, work: (tx: IDBTransaction, fail: Fail) => () => T,
        durability: IDBTransactionDurability = 'default'): Promise<T> {
        const db = await this.open();
        return new Promise<T>((resolve, reject) => {
            const tx = db.transaction(stores, mode, { durability });
            let failure: unknown, result: () => T = () => undefined as T;
            const fail: Fail = error => { failure = error; tx.abort(); };
            try { result = work(tx, fail); } catch (error) { fail(error); }
            tx.oncomplete = () => resolve(result());
            tx.onabort = () => reject(failure ?? tx.error);
        });
    }

    private read(store: StoreName, key?: string): Promise<unknown> {
        return this.run([store], 'readonly', tx => {
            const request = key === undefined ? tx.objectStore(store).getAll() : tx.objectStore(store).get(key);
            return () => request.result;
        });
    }

    /** A write. `changed` names each record that it writes, for the listeners of `onChange`. */
    private async write<T>(stores: StoreName[], work: (tx: IDBTransaction, fail: Fail, changed: Changed) => () => T,
        durability?: IDBTransactionDurability): Promise<T> {
        if (this.cleared) throw new Error('The library was deleted. Reload the page.');
        const changes: [StoreName, string][] = [];
        if (stores.includes('routes') && !stores.includes('route-list')) stores = [...stores, 'route-list'];
        if (stores.includes('rides') && !stores.includes('ride-keys')) stores = [...stores, 'ride-keys'];
        const value = await this.run(stores, 'readwrite', (tx, fail) => work(tx, fail, (store, key) => changes.push([store, key])), durability);
        if (changes.length) this.channel?.postMessage(changes);
        for (const [store, key] of changes) for (const listener of this.listeners) listener(store, key);
        if (!this.written) { this.written = true; void this.persist(); }
        return value;
    }

    /** Asks the browser to keep the library when the disk is full. Firefox asks the rider. */
    async persist(): Promise<boolean> {
        try { return await navigator.storage?.persist?.() ?? false; } catch { return false; }
    }

    /** Views can also follow commits in other tabs. Device jobs only follow this instance. */
    onChange(listener: Changed, external = false): () => void {
        this.listeners.add(listener);
        const receive = (event: MessageEvent<[StoreName, string][]>) => {
            for (const [store, key] of event.data) listener(store, key, true);
        };
        if (external) this.channel?.addEventListener('message', receive);
        return () => {
            this.listeners.delete(listener);
            this.channel?.removeEventListener('message', receive);
        };
    }

    async routes(): Promise<RouteRecord[]> {
        return (await this.read('routes') as unknown[]).filter(isRouteRecord);
    }

    /** In primary key order, so equal edit times keep their order. A missing entry alone is no reason to
     * offer to delete a route: check just that record in the same snapshot. */
    routeList(): Promise<{ routes: RouteListing[]; unreadable: string[] }> {
        return this.run(['routes', 'route-list'], 'readonly', tx => {
            const store = tx.objectStore('routes'), list = tx.objectStore('route-list');
            const ids = store.getAllKeys(), keys = list.getAllKeys(), rows = list.getAll();
            const byId = new Map<IDBValidKey, RouteListing | null>();
            rows.onsuccess = () => {
                keys.result.forEach((key, i) => byId.set(key, rows.result[i]));
                for (const id of ids.result) {
                    if (byId.has(id)) continue;
                    const missing = store.get(id);
                    missing.onsuccess = () => byId.set(id, listing(missing.result) ?? null);
                }
            };
            return () => {
                const routes: RouteListing[] = [], unreadable: string[] = [];
                for (const id of ids.result as string[]) {
                    const row = byId.get(id);
                    if (row) routes.push(row);
                    if (!row?.plan) unreadable.push(id);
                }
                return { routes, unreadable };
            };
        });
    }

    async coverItem(id: string): Promise<RouteListing | RideRecord | undefined> {
        const row = await this.read('route-list', id) as RouteListing | null | undefined;
        if (row !== undefined) return row ?? this.ride(id);
        return await this.ride(id) ?? listing(await this.read('routes', id));
    }

    rideCount(): Promise<number> {
        return this.run(['ride-keys'], 'readonly', tx => {
            const count = tx.objectStore('ride-keys').count();
            return () => count.result;
        });
    }

    async route(id: string): Promise<RouteRecord | undefined> {
        const route = await this.read('routes', id);
        if (route === undefined) return undefined;
        if (!isRouteRecord(route)) throw new Error('This saved route cannot be read.');
        return route;
    }

    /** Stores the route and deletes its draft. A stored route keeps its stored name: only `renameRoute` changes it, so a
     * save that was queued before a rename does not write the old name. */
    saveRoute<R extends RouteRecord>(route: R): Promise<R> {
        const next = structuredClone(route);
        return this.write(['routes', 'drafts'], (tx, fail, changed) => {
            const store = tx.objectStore('routes'), request = store.get(next.id);
            request.onsuccess = () => {
                if (request.result) next.name = request.result.name;
                try {
                    putRoute(tx, next);
                    tx.objectStore('drafts').delete(next.id);
                    changed('routes', next.id);
                } catch (error) { fail(error); }
            };
            return () => next;
        });
    }

    /** Stores a route as it is, over an earlier state of it and with its name: the trainer rides such a copy. */
    keepRoute(route: RouteRecord): Promise<void> {
        const record = structuredClone(route);
        return this.write(['routes'], (tx, _, changed) => {
            putRoute(tx, record);
            changed('routes', record.id);
            return () => {};
        });
    }

    /** Writes only the summary of a stored route, with no new `updatedAt`: the summary is data that the route lacked, not
     * an edit. It writes only while the stored trip is `trip`, the one that the summary was made for, so a save of another
     * tab keeps its own trip and summary. A stored trip is a structured clone of the trip that was put, so equal trips
     * give equal JSON. */
    setSummary(id: string, summary: RouteSummary, trip: unknown): Promise<void> {
        const made = JSON.stringify(trip);
        return this.write(['routes'], (tx, _, changed) => {
            const store = tx.objectStore('routes'), request = store.get(id);
            request.onsuccess = () => {
                if (!isRouteRecord(request.result) || JSON.stringify(request.result.trip) !== made) return;
                putRoute(tx, { ...request.result, summary });
                changed('routes', id);
            };
            return () => {};
        });
    }

    async draft(id: string): Promise<DraftRecord | undefined> {
        const draft = await this.read('drafts', id);
        return isDraftRecord(draft) ? draft : undefined;
    }

    /** The drafts of routes that are not stored whose trip is `usable`, newest first. */
    unstoredDrafts(usable: (trip: unknown) => boolean): Promise<DraftRecord[]> {
        return this.run(['routes', 'drafts'], 'readonly', tx => {
            const routes = tx.objectStore('routes').getAllKeys(), drafts = tx.objectStore('drafts').getAll();
            return () => (drafts.result as unknown[]).filter(isDraftRecord)
                .filter(draft => !(routes.result as IDBValidKey[]).includes(draft.id) && usable(draft.trip))
                .sort((a, b) => b.updatedAt - a.updatedAt);
        });
    }

    /** Writes a draft and asks for the commit at once. Chromium drops a transaction of a closed page unless the page
     * asked for its commit, and without `commit` the page asks only after it has handled the answer of the request. */
    saveDraft(draft: DraftRecord): Promise<void> {
        const record = structuredClone(draft);
        return this.write(['drafts'], tx => {
            tx.objectStore('drafts').put(record);
            tx.commit();
            return () => {};
        });
    }

    /** Deletes the draft of `id`, with the commit of `saveDraft`. */
    removeDraft(id: string): Promise<void> {
        return this.write(['drafts'], tx => {
            tx.objectStore('drafts').delete(id);
            tx.commit();
            return () => {};
        });
    }

    /** Adds a route as it is. False when its id is stored: one transaction checks and writes, so two tabs add it once. */
    addRoute(route: RouteRecord): Promise<boolean> {
        const record = structuredClone(route);
        return this.write(['routes'], (tx, _, changed) => {
            const store = tx.objectStore('routes'), stored = store.getKey(record.id);
            stored.onsuccess = () => {
                if (stored.result !== undefined) return;
                putRoute(tx, record);
                changed('routes', record.id);
            };
            return () => stored.result === undefined;
        });
    }

    /** Gives a stored route a new name. */
    renameRoute(id: string, name: string): Promise<RouteRecord> {
        return this.write(['routes'], (tx, fail, changed) => {
            const store = tx.objectStore('routes'), request = store.get(id);
            let next: RouteRecord;
            request.onsuccess = () => {
                if (!isRouteRecord(request.result)) return fail(new Error('This route is not in the library.'));
                next = { ...request.result, name, updatedAt: Date.now() };
                putRoute(tx, next);
                changed('routes', id);
            };
            return () => next;
        });
    }

    /** Removes a route with its draft and its cover, and takes it out of the routes that wait for the device. A route on
     * the device goes into `leaving`, so the next sync removes it there. Its Undo puts the route, its draft and its cover
     * back, at its place among the waiting routes and out of `leaving`; the active route stays. */
    removeRoute(id: string, onlyUnreadable = false): Promise<Restore> {
        return this.write(['routes', 'drafts', 'covers', 'state'], (tx, fail, changed) => {
            // Another tab may have replaced a bad record since the picker offered to remove it.
            if (onlyUnreadable) {
                const current = tx.objectStore('routes').get(id);
                current.onsuccess = () => {
                    if (listing(current.result)?.plan) fail(new Error('This route has changed. Open My routes again.'));
                };
            }
            const state = tx.objectStore('state'), taken = take(tx, ['routes', 'drafts', 'covers'], id);
            tx.objectStore('route-list').delete(id);
            changed('routes', id);
            const active = state.get('active'), waiting = state.get('waiting'), sent = state.get('sent'), leaving = state.get('leaving');
            let at = -1, left = false;
            active.onsuccess = () => { if (active.result === id) state.put(null, 'active'); };
            waiting.onsuccess = () => {
                const ids = stateChecks.waiting(waiting.result) ? waiting.result : [];
                at = ids.indexOf(id);
                if (at < 0) return;
                state.put(ids.filter(other => other !== id), 'waiting');
                changed('state', 'waiting');
            };
            leaving.onsuccess = () => {
                const ids = stateChecks.leaving(leaving.result) ? leaving.result : [];
                if (!stateChecks.sent(sent.result) || !Object.hasOwn(sent.result, id) || ids.includes(id)) return;
                state.put([...ids, id], 'leaving');
                changed('state', 'leaving');
                left = true;
            };
            return () => () => this.putBack(taken, (tx, changed) => {
                if (at >= 0) changeList(tx, 'waiting', ids => ids.includes(id) ? ids : [...ids.slice(0, at), id, ...ids.slice(at)], changed);
                if (left) changeList(tx, 'leaving', ids => ids.filter(other => other !== id), changed);
            });
        });
    }

    /** Writes back in one transaction the records that a delete took, and runs `state` for the state lists that it changed. */
    private putBack(taken: Taken[], state: (tx: IDBTransaction, changed: Changed) => void): Promise<void> {
        return this.write([...new Set(taken.map(([store]) => store)), 'state'], (tx, _, changed) => {
            for (const [store, key, value] of taken) {
                if (store === 'routes') putRoute(tx, value);
                else if (store === 'rides') putRide(tx, value);
                else if (KEYS[store]) tx.objectStore(store).put(value);
                else tx.objectStore(store).put(value, key);
                changed(store, key);
            }
            state(tx, changed);
            return () => {};
        });
    }

    /** A route or a ride by its id or key. */
    async item(id: string): Promise<RouteRecord | RideRecord | undefined> {
        const route = await this.read('routes', id);
        return isRouteRecord(route) ? route : this.ride(id);
    }

    async rides(): Promise<RideRecord[]> {
        return (await this.read('rides') as unknown[]).filter(isRideRecord);
    }

    async ride(key: string): Promise<RideRecord | undefined> {
        const ride = await this.read('rides', key);
        return isRideRecord(ride) ? ride : undefined;
    }

    /** The source file of a ride, unchanged. */
    async rideFile(key: string): Promise<Blob | undefined> {
        const file = await this.read('ride-files', key);
        return file instanceof Blob ? file : undefined;
    }

    /** Replaces the record of a stored ride, for example after a new name. */
    saveRide(ride: RideRecord): Promise<void> {
        const record = structuredClone(ride);
        return this.write(['rides'], (tx, _, changed) => {
            putRide(tx, record);
            changed('rides', record.key);
            return () => {};
        });
    }

    /** Adds a ride and its source file. False when the key is stored or deleted: then it only writes the device id of
     * `ride`, so `deviceRides` skips it. One transaction checks and writes, so two tabs add a ride once. It resolves only
     * after the data is on disk, as the device sync marks the ride as taken on the device after it. */
    addRide(ride: RideRecord, file: Blob): Promise<boolean> {
        const record = structuredClone(ride);
        return this.write(['rides', 'ride-files', 'state'], (tx, _, changed) => {
            const rides = tx.objectStore('rides'), state = tx.objectStore('state');
            const stored = rides.get(record.key), list = state.get('deleted');
            let added = false;
            list.onsuccess = () => {
                const deleted = stateChecks.deleted(list.result) ? list.result : [];
                const gone = deleted.find(d => d.key === record.key), device = record.device;
                if (stored.result) {
                    if (device && stored.result.device !== device) putRide(tx, { ...stored.result, device });
                } else if (gone) {
                    if (device && gone.device !== device) state.put(deleted.map(d => d === gone ? { ...d, device } : d), 'deleted');
                } else {
                    putRide(tx, record);
                    tx.objectStore('ride-files').put(file, record.key);
                    changed('rides', record.key);
                    added = true;
                }
            };
            return () => added;
        }, 'strict');
    }

    /** Stores a ride with its file, over an earlier state of the same ride: a ride on the trainer is kept while it goes on. */
    keepRide(ride: RideRecord, file: Blob): Promise<void> {
        const record = structuredClone(ride);
        return this.write(['rides', 'ride-keys', 'ride-files'], (tx, _, changed) => {
            putRide(tx, record);
            tx.objectStore('ride-files').put(file, record.key);
            changed('rides', record.key);
            return () => {};
        });
    }

    /** Removes a ride, its file, its cover and its photos, and adds its key to the deleted rides. Its Undo puts them back
     * and takes the key out of the deleted rides. */
    removeRide(key: string): Promise<Restore> {
        return this.write(['rides', 'ride-files', 'covers', 'state', 'photos'], (tx, _, changed) => {
            const state = tx.objectStore('state'), ride = tx.objectStore('rides').get(key), list = state.get('deleted');
            const photos = tx.objectStore('photos'), all = photos.index('ride').getAll(key);
            const taken = take(tx, ['rides', 'ride-files', 'covers'], key);
            tx.objectStore('ride-keys').delete(key);
            let added = false;
            all.onsuccess = () => {
                for (const photo of all.result as PhotoRecord[]) {
                    taken.push(['photos', photo.id, photo]);
                    photos.delete(photo.id);
                }
            };
            list.onsuccess = () => {
                const deleted = stateChecks.deleted(list.result) ? list.result : [];
                const device: string | undefined = ride.result?.device;
                added = !deleted.some(d => d.key === key);
                if (added) state.put([...deleted, { key, ...device && { device } }], 'deleted');
                changed('rides', key);
            };
            return () => () => this.putBack(taken, (tx, changed) => {
                if (added) changeList(tx, 'deleted', list => list.filter(d => d.key !== key), changed);
            });
        });
    }

    /** The device ids of the stored and the deleted rides: the rides on the device to skip. */
    async deviceRides(): Promise<Set<string>> {
        const [rides, deleted] = await Promise.all([this.rides(), this.state('deleted')]);
        return new Set([...rides, ...deleted ?? []].flatMap(ride => ride.device ? [ride.device] : []));
    }

    /** The photos of a ride, in the order of their ids. The browser reads the bytes of an image only when the image is used. */
    photos(ride: string): Promise<PhotoRecord[]> {
        return this.run(['photos'], 'readonly', tx => {
            const request = tx.objectStore('photos').index('ride').getAll(ride);
            return () => request.result as PhotoRecord[];
        });
    }

    async photo(id: string): Promise<PhotoRecord | undefined> {
        return await this.read('photos', id) as PhotoRecord | undefined;
    }

    /** The ids of all photos. */
    photoIds(): Promise<string[]> {
        return this.run(['photos'], 'readonly', tx => {
            const request = tx.objectStore('photos').getAllKeys();
            return () => request.result as string[];
        });
    }

    /** Adds a photo while its ride is stored. False when the ride is not stored or the id is stored: one transaction
     * checks and writes. */
    addPhoto(photo: PhotoRecord): Promise<boolean> {
        return this.write(['photos', 'rides'], (tx, _, changed) => {
            const photos = tx.objectStore('photos'), ride = tx.objectStore('rides').getKey(photo.ride), stored = photos.getKey(photo.id);
            let added = false;
            stored.onsuccess = () => {
                if (ride.result === undefined || stored.result !== undefined) return;
                photos.put(photo);
                changed('photos', photo.id);
                added = true;
            };
            return () => added;
        });
    }

    /** Removes a photo. A ride whose cards show it gets its cover back. */
    removePhoto(id: string): Promise<void> {
        return this.write(['photos', 'rides'], (tx, _, changed) => {
            const photos = tx.objectStore('photos'), rides = tx.objectStore('rides'), photo = photos.get(id);
            photo.onsuccess = () => {
                photos.delete(id);
                changed('photos', id);
                const ride = photo.result && rides.get(photo.result.ride);
                if (ride) ride.onsuccess = () => {
                    if (ride.result?.photo !== id) return;
                    const { photo: _, ...rest } = ride.result;
                    putRide(tx, rest);
                    changed('rides', rest.key);
                };
            };
            return () => {};
        });
    }

    /** Gives the cards of a stored ride the photo `id`, or with null their cover again. */
    setCardPhoto(key: string, id: string | null): Promise<void> {
        return this.write(['rides'], (tx, _, changed) => {
            const rides = tx.objectStore('rides'), ride = rides.get(key);
            ride.onsuccess = () => {
                if (!isRideRecord(ride.result)) return;
                const { photo: _, ...rest } = ride.result;
                putRide(tx, id === null ? rest : { ...rest, photo: id });
                changed('rides', key);
            };
            return () => {};
        });
    }

    async cover(id: string): Promise<CoverRecord | undefined> {
        return await this.read('covers', id) as CoverRecord | undefined;
    }

    /** Saves a cover only while its route or ride exists: a cover that renders while the rider deletes its record is dropped. */
    saveCover(cover: CoverRecord): Promise<void> {
        return this.write(['covers', 'routes', 'rides'], (tx, _, changed) => {
            const route = tx.objectStore('routes').getKey(cover.id), ride = tx.objectStore('rides').getKey(cover.id);
            ride.onsuccess = () => {
                if (route.result === undefined && ride.result === undefined) return;
                tx.objectStore('covers').put(cover);
                changed('covers', cover.id);
            };
            return () => {};
        });
    }

    async state<K extends keyof LibraryState>(key: K): Promise<LibraryState[K] | undefined> {
        const value = await this.read('state', key);
        return stateChecks[key](value) ? value as LibraryState[K] : undefined;
    }

    setState<K extends keyof LibraryState>(key: K, value: LibraryState[K]): Promise<void> {
        return this.write(['state'], (tx, _, changed) => {
            tx.objectStore('state').put(value, key);
            changed('state', key);
            return () => {};
        });
    }

    /** Reads a state value and writes `change` of it, in one transaction, so two changes of one tab or of two tabs do not
     * lose each other. */
    changeState<K extends keyof LibraryState>(key: K, change: (value: LibraryState[K] | undefined) => LibraryState[K]): Promise<LibraryState[K]> {
        return this.write(['state'], (tx, fail, changed) => {
            const store = tx.objectStore('state'), request = store.get(key);
            let next: LibraryState[K];
            request.onsuccess = () => {
                try {
                    next = change(stateChecks[key](request.result) ? request.result as LibraryState[K] : undefined);
                    store.put(next, key);
                    changed('state', key);
                } catch (error) { fail(error); }
            };
            return () => next;
        });
    }

    /** All records except the covers and the photos, read in one transaction. */
    contents(): Promise<Contents> {
        return this.run(['routes', 'rides', 'ride-files', 'state'], 'readonly', tx => {
            const all = (store: StoreName) => ({ keys: tx.objectStore(store).getAllKeys(), values: tx.objectStore(store).getAll() });
            const routes = tx.objectStore('routes').getAll(), rides = tx.objectStore('rides').getAll();
            const files = all('ride-files'), state = all('state');
            const pairs = ({ keys, values }: ReturnType<typeof all>) => keys.result.map((key, i) => [key as string, values.result[i]] as const);
            return () => ({
                routes: routes.result.filter(isRouteRecord),
                rides: rides.result.filter(isRideRecord),
                files: new Map(pairs(files).filter((pair): pair is readonly [string, Blob] => pair[1] instanceof Blob)),
                state: Object.fromEntries(pairs(state).filter(([key, value]) => Object.hasOwn(stateChecks, key) && stateChecks[key as keyof LibraryState](value))),
            });
        });
    }

    /** Adds in one transaction each route whose id is new, and each ride whose key is neither stored nor deleted. It takes
     * the state of `contents` only when the library is empty: no route, no ride and no deleted ride. */
    merge(contents: Contents): Promise<{ routes: number; rides: number; empty: boolean }> {
        // Strict, as in `addRide`: the device sync can mark a restored device ride as taken after this commit.
        return this.write(['routes', 'rides', 'ride-files', 'state'], (tx, _, changed) => {
            const routes = tx.objectStore('routes'), rides = tx.objectStore('rides'), state = tx.objectStore('state');
            const routeIds = routes.getAllKeys(), rideKeys = rides.getAllKeys(), list = state.get('deleted');
            const result = { routes: 0, rides: 0, empty: false };
            list.onsuccess = () => {
                const local = stateChecks.deleted(list.result) ? list.result : [];
                result.empty = !routeIds.result.length && !rideKeys.result.length && !local.length;
                if (result.empty) for (const [key, value] of Object.entries(contents.state)) state.put(value, key);
                const deleted = result.empty ? contents.state.deleted ?? [] : local;
                const skip = new Set([...rideKeys.result, ...deleted.map(d => d.key)]), known = new Set(routeIds.result);
                for (const route of contents.routes) {
                    if (known.has(route.id)) continue;
                    known.add(route.id);
                    putRoute(tx, route);
                    changed('routes', route.id);
                    result.routes++;
                }
                for (const ride of contents.rides) {
                    if (skip.has(ride.key)) continue;
                    putRide(tx, ride);
                    tx.objectStore('ride-files').put(contents.files.get(ride.key), ride.key);
                    changed('rides', ride.key);
                    result.rides++;
                }
            };
            return () => result;
        }, 'strict');
    }

    /** Empties all stores after the writes before it. From this call on, this object refuses each write, so a later
     * save of a page brings nothing back: the page reloads. After a failed clear it takes writes again. */
    clear(): Promise<void> {
        const first = !this.cleared, cleared = this.write(STORES, tx => {
            for (const store of STORES) tx.objectStore(store).clear();
            return () => {};
        });
        this.cleared = true;
        return cleared.catch(error => { if (first) this.cleared = false; throw error; });
    }

    async close(): Promise<void> {
        this.channel?.close();
        this.channel = undefined;
        (await this.database)?.close();
    }
}
