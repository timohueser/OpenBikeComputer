import { planTitle } from '../planner/trip';
import { isTrip } from '../planner/trip-validation';
import { isRouteRecord, type RouteListing } from './records';
import { sentKey } from './summary';

/** The list is disposable. A malformed record keeps its key so the picker can offer recovery. */
export function listing(record: unknown): RouteListing | undefined {
    if (!isRouteRecord(record)) return;
    const { id, name, updatedAt, summary, trip } = record;
    // Structured clone also accepts non-JSON values such as cycles. One bad trip must not block an upgrade.
    let key = '';
    try { key = sentKey(record); } catch { /* No device file can match. */ }
    if (!key || !isTrip(trip)) return { id, name: name || 'Route that cannot be read', updatedAt, summary, plan: false, sentKey: key };
    return { id, name: name || planTitle(trip), updatedAt, summary, plan: true, sentKey: key };
}

export function putRoute(tx: IDBTransaction, record: unknown) {
    const store = tx.objectStore('routes');
    store.put(record);
    tx.objectStore('route-list').put(listing(record) ?? null, (record as { id: string }).id);
}

/** The version transaction either finishes the index or leaves the old database intact for the next open. */
export function indexRoutes(tx: IDBTransaction) {
    const list = tx.objectStore('route-list'), cursor = tx.objectStore('routes').openCursor();
    cursor.onsuccess = () => {
        const row = cursor.result;
        if (!row) return;
        list.put(listing(row.value) ?? null, row.primaryKey);
        row.continue();
    };
}
