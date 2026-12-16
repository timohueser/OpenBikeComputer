/** The state of a route on the device, from the library state that the device sync writes. */
import { allOnCard, type LibraryState, type RouteListing, type RouteRecord } from '../../lib/library/records';
import { sentKey } from '../../lib/library/summary';
import { remembered } from '../../lib/device-sync/remembered.svelte';

export type DeviceState = 'waiting' | 'sent' | 'changed';

export const stateText: Record<DeviceState, string> = {
    waiting: 'Waits for the device',
    sent: 'On the device',
    changed: 'Changed since it was sent',
};

/** A route that waits to go to the device; else a route on the card of the remembered device, which changed when its name
 * or its trip is not the sent one. A route sent to another card, or whose last send did not finish, or whose trip object
 * is gone while its days are there, is not on the device. The day routes that the rider deleted on the device do not
 * change it, because a send would not put them. */
export function deviceState(route: RouteRecord | RouteListing, waiting: LibraryState['waiting'] | undefined, sent: LibraryState['sent'] | undefined): DeviceState | undefined {
    if (waiting?.includes(route.id)) return 'waiting';
    const copy = sent?.[route.id];
    if (!allOnCard(copy, remembered.device?.storeId)) return undefined;
    return copy!.key === ('trip' in route ? sentKey(route) : route.sentKey) ? 'sent' : 'changed';
}

/** Adds the route to the routes that wait for the device, or takes it out. */
export const waitingWith = (id: string, on: boolean) => (ids: string[] | undefined) =>
    on ? [...(ids ?? []).filter(other => other !== id), id] : (ids ?? []).filter(other => other !== id);
