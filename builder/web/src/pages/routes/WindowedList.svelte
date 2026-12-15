<!-- A long list that draws only the rows in its view and a few around them, so that its work follows the view and not the
     length of the list. A row that is not drawn leaves its height, and each drawn row tells its place in the whole list.
     The two ends of the list, the selected row, and the row with the focus with the rows beside it stay drawn wherever the
     list is, so Tab moves through the list as through a whole one, and the card of the selected row finds its row. So
     does the row that the list holds in its place, so a new list that has the row keeps it where it was. -->
<script lang="ts" generics="T">
    import { tick, type Snippet } from 'svelte';
    import { drawnRows, ROW_PX, type Place } from './window';

    let { rows, keyOf, current, place = $bindable(), row, empty }: {
        rows: T[];
        keyOf: (row: T) => string;
        /** The key of the selected row: the list shows it when it changes. */
        current?: string;
        /** Where the list is, which the list tells: a list at its top has no place. */
        place?: Place;
        row: Snippet<[T]>;
        /** The text of a list with no row. */
        empty: string;
    } = $props();

    let box = $state<HTMLElement>();
    let top = $state(0), view = $state(0);
    /** The row with the focus, and the row that `show` brings: its caller can give it the focus. The list forgets the
     * first only when the focus goes to an element outside it: a focus that moves inside the list finds the next row
     * drawn, and a window that the rider comes back to finds the row that had the focus. */
    let focused = $state<string>(), wanted = $state<string>();
    /** The height of each row that the list drew, by key. The list reads them when it scrolls. */
    const heights = new Map<string, number>();
    const keys = $derived(rows.map(keyOf));
    const indexOf = $derived(new Map(keys.map((key, index) => [key, index])));
    const kept = $derived.by(() => {
        const at = indexOf.get(focused!);
        return [indexOf.get(current!), indexOf.get(wanted!), indexOf.get(place?.key!), ...at === undefined ? [] : [at - 1, at, at + 1]];
    });
    const drawn = $derived(drawnRows(keys.map(key => heights.get(key) ?? ROW_PX), top, view, kept));

    /** The first drawn row in the view, its place there, and where the list was scrolled to. The list holds the row in
     * its place while the rows over it change: a row drawn for the first time has its real height, which the observer
     * of the sizes tells, and a new list can have other rows over the view. A list at its top holds nothing, so rows that
     * come first show. Scroll anchoring is off, so every browser holds the same row. */
    let held: { row: HTMLElement; top: number; scrolled: number } | undefined;
    function mark() {
        const within = box!.getBoundingClientRect();
        held = undefined;
        if (box!.scrollTop) for (const row of box!.querySelectorAll<HTMLElement>(':scope > [data-id]')) {
            const at = row.getBoundingClientRect();
            if (at.bottom <= within.top || at.top >= within.bottom) continue;
            held = { row, top: at.top - within.top, scrolled: box!.scrollTop };
            break;
        }
        place = held && { key: held.row.dataset.id!, top: held.top };
    }
    /** After a scroll, the mark is of the place before it until the scroll event marks again: nothing to hold. A list
     * that got `shorter` can have moved by itself, to its new end, which is no scroll. */
    function hold(shorter = false) {
        if (!box || !held?.row.isConnected || (!shorter && box.scrollTop !== held.scrolled)) return;
        const move = held.row.getBoundingClientRect().top - box.getBoundingClientRect().top - held.top;
        if (Math.abs(move) >= 1) box.scrollTop += move;
        held.scrolled = box.scrollTop;
    }
    // A new list can have another row at the top of its view without a scroll.
    $effect(() => {
        void rows;
        hold(true);
        if (box) mark();
    });

    const sizes = new ResizeObserver(entries => {
        for (const { target, borderBoxSize: [{ blockSize }] } of entries) {
            if (target === box) view = blockSize;
            else if (blockSize) heights.set((target as HTMLElement).dataset.id!, blockSize);
        }
        // After a jump, the rows of the view are drawn only now: the scroll event found none to mark.
        if (held) hold();
        else mark();
    });
    function measure(node: Element) {
        sizes.observe(node);
        return { destroy: () => sizes.unobserve(node) };
    }

    /** Scrolls the list, and nothing else, until the row of `key` is in its view, or with `top` until the row starts that
     * far under the top of the view, and gives the row. */
    export async function show(key: string, top?: number): Promise<HTMLElement | undefined> {
        wanted = key;
        await tick();
        const row = box?.querySelector<HTMLElement>(`:scope > [data-id="${CSS.escape(key)}"]`);
        if (!box || !row) return;
        const within = box.getBoundingClientRect(), at = row.getBoundingClientRect();
        if (top !== undefined) box.scrollTop += at.top - within.top - top;
        else if (at.top < within.top) box.scrollTop -= within.top - at.top;
        else if (at.bottom > within.bottom) box.scrollTop += at.bottom - within.bottom;
        return row;
    }
    $effect(() => {
        if (current !== undefined) void show(current);
    });
</script>

<ul bind:this={box} use:measure onscroll={() => { top = box!.scrollTop; wanted = undefined; mark(); }}
    onfocusin={event => focused = (event.target as Element).closest<HTMLElement>('li')?.dataset.id}
    onfocusout={event => { if (event.relatedTarget && !box!.contains(event.relatedTarget as Node)) focused = undefined; }}>
    {#each drawn as { index, gap } (keys[index])}
        {#if gap}<li aria-hidden="true" style:height="{gap}px"></li>{/if}
        <li data-id={keys[index]} aria-posinset={index + 1} aria-setsize={rows.length} use:measure>{@render row(rows[index])}</li>
    {:else}
        <li class="note">{empty}</li>
    {/each}
</ul>

<style>
    /* The rows reach 10 px past the column, so the light of a row has room around its picture. */
    ul {
        flex: 1;
        min-height: 0;
        margin: 0 -10px;
        padding: 0;
        overflow: auto;
        overflow-anchor: none;
        list-style: none;
    }
    li {
        position: relative;
    }
    .note {
        margin: 4px 0;
        padding: 10px;
        color: var(--ink-soft);
    }
    @media (max-width: 760px) {
        ul {
            max-height: 60vh;
        }
    }
</style>
