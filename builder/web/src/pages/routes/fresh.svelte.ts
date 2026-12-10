/** The routes and rides that the rider added from files since the app loaded. The list of the Routes page shows them on top
 * with the tag "New". The marks are in memory only: a mark goes when the page of its entry opens, and all go with a load. */
import { untrack } from 'svelte';
import { SvelteSet } from 'svelte/reactivity';
import { router } from '../../lib/router.svelte';

export const fresh = new SvelteSet<string>();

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
