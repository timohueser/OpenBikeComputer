/** What the list of the Routes page gets from other pages, in memory only. The routes and rides that the rider added from
 * files since the app loaded show on top with the tag "New": a mark goes when the page of its entry opens, and all go with a
 * load. A route or a ride that the rider deleted on its page comes with its Undo to its tab, where the delete leads. */
import { untrack } from 'svelte';
import { SvelteSet } from 'svelte/reactivity';
import type { Restore } from '../../lib/library/store';
import { router } from '../../lib/router.svelte';

export const fresh = new SvelteSet<string>();

/** The route or the ride that the rider deleted on its page, with its Undo, for the tab of Routes that the delete leads
 * to. That page takes it, so it lives only as long as the page. */
export const deleted: { entry?: { key: string; name: string; undo: Restore } } = {};

// The page of a route or a ride, and the planner, has the id of its entry in the address.
$effect.root(() => {
    $effect(() => {
        const id = router.id;
        if (id) untrack(() => fresh.delete(id));
    });
});

/** Opening the entry of a row takes the marks of all its rides: the link of a trip opens its first day only. */
export const seen = (ids: string[]) => { for (const id of ids) fresh.delete(id); };

/** The items that `isNew` marks, then the others, each part in its order. */
export const newFirst = <T>(items: T[], isNew: (item: T) => boolean): T[] =>
    [...items.filter(isNew), ...items.filter(item => !isNew(item))];
