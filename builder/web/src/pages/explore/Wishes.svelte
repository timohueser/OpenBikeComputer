<!-- The panel of "On the way": the wishes, in two groups, on the way and the route. A tick makes a wish a must, which keeps
     only the hikes that meet it; with Must off, it orders the hikes. Each wish counts the hikes inside the limits that
     meet it. A wish with no data for the loaded hikes, or that leaves no hike, is not offered; "Official route" shows only
     while a made route is loaded. "Free of snow" holds the day of the hike. -->
<script lang="ts">
    import type { FactsPlace } from '../../lib/planner/signed-routes';
    import Icon from '../../lib/ui/Icon.svelte';
    import { pop, unfold } from '../../lib/ui/motion';
    import { wishesOf, type Query, type Wish } from './search';
    import { ROUTE_WISHES, WAY_WISHES, wishIcon, wishLabel } from './words';

    let { query, today, counts, place, onchange }: {
        query: Query;
        /** No day before it can be chosen. */
        today: string;
        /** The count of each wish; null with no data. */
        counts: Map<Wish, number | null>;
        place: (id: string) => FactsPlace | undefined;
        onchange: (change: Partial<Query>) => void;
    } = $props();

    const passes = $derived(wishesOf(query).filter(wish => wish.startsWith('via:')));

    /** An untick of "Free of snow" also sets the day back to today: the day counts only for that wish. */
    function set(wish: Wish, level: 'nice' | 'must' | undefined) {
        const wishes = { ...query.wishes };
        if (level) wishes[wish] = level;
        else delete wishes[wish];
        onchange(wish === 'snow' && !level ? { wishes, date: today } : { wishes });
    }
    /** A new day ticks "Free of snow". */
    function setDay(date: string) {
        if (date >= today) onchange({ date, wishes: { ...query.wishes, snow: query.wishes.snow ?? 'must' } });
    }
</script>

<div class="groups">
    <section>
        <h3>On the way</h3>
        <div class="wishes">
            {#each [...passes, ...WAY_WISHES] as wish (wish)}{@render row(wish)}{/each}
        </div>
        <p class="hint"><Icon name="pin" size={14} />Or click a summit, hut or lake on the map.</p>
    </section>
    <section>
        <h3>The route</h3>
        <div class="wishes">
            {#each ROUTE_WISHES.filter(wish => wish !== 'official' || typeof counts.get(wish) === 'number' || query.wishes.official) as wish (wish)}{@render row(wish)}{/each}
        </div>
    </section>
</div>
<p class="hint">With Must, only hikes that have it. Without, hikes that have it come first.</p>

{#snippet row(wish: Wish)}
    {@const level = query.wishes[wish]}
    {@const count = counts.get(wish)}
    {@const none = !level && (count === null || (count === 0 && wish !== 'snow'))}
    <div class="wish" class:on={!!level}>
        <button type="button" class="pick" aria-pressed={!!level} disabled={none} onclick={() => set(wish, level ? undefined : 'must')}>
            <span class="box"><Icon name="check" size={14} /></span><span class="icon"><Icon name={wishIcon(wish, place)} /></span><span class="label">{wishLabel(wish, place)}</span>
        </button>
        {#if level}
            <button type="button" class="obc-key obc-small must" aria-pressed={level === 'must'} title={level === 'must' ? 'Only hikes that have this' : 'Hikes that have this come first'}
                in:pop onclick={() => set(wish, level === 'must' ? 'nice' : 'must')}>
                <Icon name={level === 'must' ? 'lock' : 'unlock'} size={14} />Must
            </button>
        {/if}
        <span class="count" title={count === null ? 'No data for the hikes here' : undefined}>{count === null ? 'no data' : count}</span>
        {#if wish === 'snow' && count !== null}
            <label class="day" transition:unfold>on <input type="date" min={today} value={query.date} aria-label="Day of the hike" onchange={event => setDay(event.currentTarget.value)} /></label>
        {/if}
    </div>
{/snippet}

<style>
    .groups {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(240px, 1fr));
        gap: 10px 18px;
        width: 580px;
        max-width: 100%;
        padding: 10px 12px 4px;
    }
    section {
        display: flex;
        flex-direction: column;
        gap: 4px;
    }
    h3 {
        margin: 0;
        color: var(--ink-soft);
        font: 400 13px var(--sans);
    }
    .hint {
        display: flex;
        align-items: flex-start;
        gap: 6px;
        margin: 4px 0 0;
        padding: 0 12px 10px;
        color: var(--ink-soft);
        font-size: 13px;
        line-height: 1.4;
    }
    section .hint {
        padding: 0;
    }
    .day {
        display: flex;
        grid-column: 1 / -1;
        align-items: center;
        gap: 6px;
        margin: -4px 0 6px 30px;
        color: var(--ink-soft);
        font-size: 13px;
    }
    .day input {
        height: 28px;
        padding: 0 6px;
        border: 1px solid var(--line-strong);
        border-radius: var(--radius-control);
        background: var(--key);
        color: var(--ink);
        font: 600 13px var(--sans);
    }
    .wishes {
        display: flex;
        flex-direction: column;
        margin: 0 -8px;
    }
    .wish {
        display: grid;
        grid-template-columns: minmax(0, 1fr) auto minmax(26px, auto);
        align-items: center;
        gap: 8px;
        padding: 0 8px;
        border-radius: var(--radius-control);
        transition: background-color var(--tint) var(--arrive);
    }
    .wish:hover:not(:has(.pick:disabled)) {
        background: var(--tan-1);
    }
    .pick {
        display: flex;
        grid-column: 1;
        align-items: center;
        gap: 8px;
        min-width: 0;
        min-height: 38px;
        padding: 0;
        border: 0;
        background: none;
        color: var(--ink);
        font: 600 14px var(--sans);
        text-align: left;
        cursor: pointer;
    }
    .pick:focus-visible {
        outline: none;
    }
    .pick:focus-visible > .box {
        outline: 2px solid var(--ink);
        outline-offset: 2px;
    }
    /* A wish that no hike here meets is off: its box, its icon and its name are grey. */
    .pick:disabled {
        color: var(--key-off);
        cursor: default;
    }
    /* The box of `Check`: on, it is amber. */
    .box {
        display: grid;
        flex: none;
        place-items: center;
        box-sizing: border-box;
        width: 20px;
        height: 20px;
        border: 1px solid var(--line-strong);
        border-radius: 4px;
        background: var(--key);
        color: var(--on-amber);
        transition: background-color var(--tint) var(--arrive);
    }
    .box :global(svg) {
        visibility: hidden;
    }
    .pick:disabled > .box {
        border-color: var(--tan-2);
    }
    [aria-pressed="true"] > .box {
        border-color: var(--amber-deep);
        background: var(--amber);
    }
    [aria-pressed="true"] > .box :global(svg) {
        visibility: visible;
    }
    .icon {
        display: flex;
        color: var(--ink-soft);
    }
    .on .icon {
        color: var(--ink);
    }
    .pick:disabled .icon {
        color: inherit;
    }
    .label {
        overflow: hidden;
        text-overflow: ellipsis;
    }
    .must {
        grid-column: 2;
    }
    .count {
        grid-column: 3;
        color: var(--ink-soft);
        font: 13px var(--mono);
        font-variant-numeric: tabular-nums;
        text-align: right;
        white-space: nowrap;
    }
</style>
