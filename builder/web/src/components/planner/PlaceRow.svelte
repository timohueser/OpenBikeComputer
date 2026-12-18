<script lang="ts">
    import Icon from '../../lib/ui/Icon.svelte';
    import OpeningStatus from './OpeningStatus.svelte';
    import { placeIcon } from '../../lib/planner/poi-kinds';
    import type { resultFacts } from '../../lib/planner/search/presentation';
    import type { Place } from '../../lib/planner/editor';

    let { place, distance, facts, selected = false, hovered = false, onHover, onSelect }: {
        place: Place;
        /** The right column, such as the km mark over the distance off the route. */
        distance: { main: string; sub?: string };
        facts: ReturnType<typeof resultFacts>;
        selected?: boolean;
        hovered?: boolean;
        onHover?: (id: string | null) => void;
        onSelect: (place: Place) => void;
    } = $props();
</script>

<!-- A row that the map lights scrolls into view. The pointer on the row, or on its action beside it, lights it too, and
     must not move it. -->
<button type="button" class="place-row" class:selected class:hovered onmouseenter={() => onHover?.(place.id)} onmouseleave={() => onHover?.(null)} onfocus={() => onHover?.(place.id)} onblur={() => onHover?.(null)} onclick={() => onSelect(place)}
    {@attach row => { if (hovered && !row.parentElement?.matches(':hover')) row.scrollIntoView({ block: 'nearest', behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' }); }}>
    <span class="place-icon" class:geographic={!!facts.marker} class:street={facts.marker === 'street'}>
        {#if facts.marker}<Icon name={facts.marker} size={18} />{:else}<Icon path={placeIcon(place.category)} size={16} />{/if}
    </span>
    <span class="name">
        <strong>{place.label}</strong>
        {#if facts.kind || facts.locality}
            <small class:wide={!distance.sub}>{#if facts.kind}<b class:geographic={!!facts.marker}>{facts.kind}</b>{/if}{facts.kind && facts.locality ? ' · ' : ''}{facts.locality}</small>
        {/if}
        {#if place.hoursStatus}<OpeningStatus value={place.hoursStatus} />{/if}
    </span>
    <span class="distance"><b>{distance.main}</b>{#if distance.sub}<span>{distance.sub}</span>{/if}</span>
</button>

<style>
    /* The name and the km mark in the first line, the facts and the distance off the route under them. */
    .place-row {
        display: grid;
        grid-template-columns: 28px minmax(0, 1fr) auto;
        gap: 2px 10px;
        align-items: center;
        width: 100%;
        padding: 10px 0;
        border: 0;
        background: none;
        color: var(--ink);
        font: inherit;
        text-align: left;
        cursor: pointer;
    }
    .place-row:focus-visible { outline: 2px solid var(--ink); outline-offset: 2px; }
    .name, .distance { display: contents; }
    .place-icon { display: grid; grid-area: 1 / 1; place-items: center; box-sizing: border-box; width: 28px; height: 28px; border: 1.5px solid var(--ink); border-radius: 50%; background: var(--panel); color: var(--ink); }
    .place-icon:where(.geographic) { border-radius: var(--radius-frame); border-color: var(--water); background: var(--water); color: var(--panel); }
    .place-icon:where(.street) { background: var(--panel); color: var(--water); }
    .geographic :global(svg) { stroke-width: 1.9; }
    strong { grid-area: 1 / 2; overflow: hidden; font: 700 15px/1.35 var(--sans); text-overflow: ellipsis; white-space: nowrap; }
    small { grid-area: 2 / 2; color: var(--ink-soft); font: 400 13px/1.4 var(--sans); overflow-wrap: anywhere; }
    small.wide { grid-column-end: -1; }
    small b { color: var(--ink); font-weight: 700; }
    small b.geographic { color: var(--water); }
    .name > :global(.status-line) { grid-column: 2; }
    .distance b { grid-area: 1 / 3; font: 700 13px/1.35 var(--mono); text-align: right; white-space: nowrap; }
    .distance span { grid-area: 2 / 3; color: var(--ink-soft); font: 400 12px/1.4 var(--sans); text-align: right; white-space: nowrap; }
</style>
