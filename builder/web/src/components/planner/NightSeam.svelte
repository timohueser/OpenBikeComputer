<!-- A stop expands to its accommodation choices. Only a selection previews a different day end. -->
<script lang="ts">
    import Icon from '../../lib/ui/Icon.svelte';
    import StayChip from './StayChip.svelte';
    import { dayColor } from '../../lib/planner/day-colors';
    import { allStay, duration, planView, provisionalDays, type Day, type Trip } from '../../lib/planner/editor';
    import type { NightChoices, NightPreview } from '../../lib/planner/night-stops.svelte';
    import { placeCategories } from '../../lib/planner/poi-kinds';
    import type { RoutingLine } from '../../lib/planner/routing';
    import { kindLabel, sleepIcon, stayIcon, stayKind } from '../../lib/planner/search/presentation';
    import { daysAround, evenStop, proposal, stayNouns, stopCounts, suitable, type Stop, type StopPlace } from '../../lib/planner/stops';
    import { clock, distanceIn } from '../../lib/settings/format';
    import { settings } from '../../lib/settings/settings.svelte';
    import { speed, still, unfold } from '../../lib/ui/motion';

    let { trip, line, day, theme, nights, hoveredId = null, onHover, onEnd }: {
        trip: Trip;
        line?: RoutingLine;
        /** The day that ends at this night, as the trip has it. */
        day: Day;
        theme: 'light' | 'dark';
        nights: NightChoices;
        /** The place of the open stop under the pointer, in the list or on the map. */
        hoveredId?: string | null;
        onHover?: (id: string | null) => void;
        onEnd: (preview: NightPreview | null) => void;
    } = $props();

    interface Row {
        stop: Stop;
        /** The places of the kinds of the night, in route order. */
        places: StopPlace[];
        /** The one place of a stop that is no town. */
        lone?: StopPlace;
        /** Where the day ends at the stop, in km, and the two days around that end. */
        km: number;
        days: [Day, Day];
    }

    const night = $derived(day.number);
    const kinds = $derived(nights.kinds(night));
    const found = $derived(nights.found(night));
    const window = $derived(nights.window(night));
    const rows = $derived((found?.state === 'ready' ? found.stops : []).flatMap((stop): Row[] => {
        const places = suitable(stop, kinds).sort((a, b) => a.km - b.km);
        if (!places.length) return [];
        const lone = places.length === 1 ? places[0] : undefined, km = lone?.km ?? proposal(stop, kinds).km;
        return [{ stop, places, lone, km, days: daysAround(trip, line, night, km) }];
    }));
    const even = $derived(evenStop(rows.map(row => row.stop), trip, line, night));
    // Huts, hostels and hotels share one icon, so one count stands for them.
    const icons = [...new Set(allStay.map(stayIcon))];
    const counts = (places: StopPlace[]) => icons.map(icon => ({ icon, count: places.filter(p => sleepIcon(p.place.placeKind) === icon).length }))
        .filter(({ count }) => count);

    const kindOf = (p: StopPlace) => p.place.placeKind ? kindLabel(p.place.placeKind) : placeCategories[p.place.category].label.toLowerCase();
    // Search names an unnamed place after its kind.
    const named = (p: StopPlace) => p.place.label.toLowerCase() !== kindOf(p);
    const nameOf = (p: StopPlace) => named(p) ? p.place.label : `Unnamed ${kindOf(p)}`;
    const about = (p: StopPlace, where: string | false) => [named(p) && kindOf(p), where].filter(Boolean).join(' · ');
    const near = ({ stop, lone }: Row) => about(lone!, stop.name !== lone!.place.label && `near ${stop.name}`);
    const away = (p: StopPlace) => about(p, p.off < .15 ? 'on the route' : `${distanceIn(p.off * 1000).toFixed(1)} ${settings.units} off the route`);
    const isShelter = (p: StopPlace) => stayKind(p.place.placeKind) === 'shelter';
    const length = (km: number) => distanceIn(km * 1000).toFixed(1);

    const id = $props.id();
    // The selected place of the open stop; no place selects its town.
    let picked = $state<string | null>(null);
    let sheltersOpen = $state(false);
    const open = $derived(rows.find(row => row.stop.id === nights.stopId));
    // The list or the map opens a stop: it opens with its town selected and its shelters folded.
    $effect.pre(() => {
        void nights.stopId;
        picked = null;
        sheltersOpen = false;
    });
    const selected = $derived(open && (open.lone ?? open.places.find(p => p.place.id === picked)));
    // A place of the open stop picked on the map selects it here too; a closed callout keeps the selection.
    $effect(() => {
        const shown = nights.shownId;
        if (shown && open?.places.some(p => p.place.id === shown)) picked = shown;
    });
    const shelters = $derived(open?.places.filter(isShelter) ?? []);
    // Shelters fold into one row beside other places.
    const folded = $derived(shelters.length > 1 && shelters.length < (open?.places.length ?? 0));

    // The stop of the day end of the trip: the suggestion, or the stop that holds the place or the town that the rider set.
    const current = $derived.by(() => {
        const pinned = day.pinned;
        if (!pinned) return rows.find(row => row.stop.id === nights.around(night)?.stop.id);
        return rows.find(({ stop }) => stop.name === pinned.label || stop.sleep.some(p => p.place.id === pinned.placeId));
    });
    const at = $derived(open ?? current);
    $effect(() => {
        const total = planView(trip, line).total;
        if (!open || !total) return;
        const km = selected?.km ?? open.km;
        onEnd({ night, town: open.stop.name, placeId: selected?.place.id, days: provisionalDays(trip, line, night, km / total), off: selected?.off ?? 0 });
        return () => onEnd(null);
    });

    let returnTo: string | null = null;
    function close(row: Row) {
        returnTo = row.stop.id;
        nights.open(null);
    }
    function select(place: StopPlace | null) {
        picked = place?.place.id ?? null;
        nights.selectPlace(place?.place ?? null);
    }
    // A checked radio fires no change, so a click on it shows its place again.
    function again(place: StopPlace | null) {
        if ((place ?? undefined) === selected) select(place);
    }

    /** A new row fades in after the rows above it. Its parts fade, not the row, so its node stays over the rail. */
    function appear(row: HTMLElement) {
        if (still()) return;
        const delay = Math.min([...row.parentElement!.children].indexOf(row), 8) * 20;
        for (const part of (row.querySelector('.row') ?? row).children) {
            if (part.tagName !== 'INPUT') part.animate({ opacity: [0, 1] }, { duration: speed.open, delay, easing: getComputedStyle(row).getPropertyValue('--arrive'), fill: 'backwards' });
        }
    }
</script>

{#snippet option(p: StopPlace)}
    <label class="row place" class:at={p === selected} class:lit={hoveredId === p.place.id} onmouseenter={() => onHover?.(p.place.id)} onmouseleave={() => onHover?.(null)} {@attach appear}>
        <input type="radio" name={id} checked={p === selected} onchange={() => select(p)} onclick={() => again(p)} />
        <span class="node"></span>
        <Icon name={sleepIcon(p.place.placeKind)} size={16} />
        <span class="text"><strong>{nameOf(p)}</strong><small class="about">{away(p)}</small></span>
        <span class="fig"><b>{length(daysAround(trip, line, night, p.km)[0].distance)}<small>{settings.units}</small></b></span>
    </label>
{/snippet}

<!-- `data-glide` marks what the day list moves when a stop opens or closes. -->
<section class="night-seam" aria-labelledby="{id}-title" style:--day={dayColor(night, theme)}>
    <header>
        <h2 id="{id}-title">Where day {night} ends</h2>
        <StayChip value={kinds} label={`Places to sleep on night ${night}`} onChange={kinds => nights.setKinds(night, kinds)}
            onReset={trip.nightStay?.[night] ? () => nights.setKinds(night, null) : undefined} resetLabel="Same as the trip" />
    </header>
    {#if !window}
        <p class="state" data-glide>The towns to sleep in appear when the route is ready.</p>
    {:else if found?.state === 'ready'}
        {#if rows.length}
            <ul aria-label={`Stops for night ${night}`}>
                {#each rows as row (row.stop.id)}
                    {@const { stop, lone, days } = row}
                    {@const title = lone ? nameOf(lone) : stop.name}
                    <li data-glide {@attach appear}>
                        {#if row === open}
                            <!-- svelte-ignore a11y_interactive_supports_focus -->
                            <div class="stop" role="radiogroup" aria-label={`Where you sleep on night ${night}`}
                                onkeydown={event => {
                                    if (event.key !== 'Escape') return;
                                    event.stopPropagation();
                                    if (nights.shownId) nights.selectPlace(null);
                                    else close(row);
                                }}>
                                <div class="head">
                                    <label class="row" class:lone class:at={!!lone || !selected}>
                                        <input type="radio" name={id} checked={!!lone || !selected} onchange={() => select(null)} onclick={() => again(lone ?? null)}
                                            {@attach node => node.focus({ preventScroll: true })} />
                                        <span class="node"></span>
                                        <span class="text"><strong>{title}</strong><small class="about">{lone ? near(row) : `Anywhere in ${stop.name}`}</small></span>
                                    </label>
                                    <button type="button" class="close obc-key obc-small obc-quiet obc-square" aria-label={`Close ${title}`} onclick={() => close(row)}><Icon name="up" size={16} /></button>
                                </div>
                                {#if !lone}
                                    {#each folded ? row.places.filter(p => !isShelter(p)) : row.places as p (p.place.id)}{@render option(p)}{/each}
                                    {#if folded}
                                        {@const shown = sheltersOpen || (!!selected && isShelter(selected))}
                                        <button type="button" class="row place fold" aria-expanded={shown} onclick={() => sheltersOpen = !shown}>
                                            <Icon name={stayIcon('shelter')} size={16} /><span class="text">{shelters.length} shelters</span><Icon name={shown ? 'up' : 'chevron'} size={14} />
                                        </button>
                                        {#if shown}<div transition:unfold>{#each shelters as p (p.place.id)}{@render option(p)}{/each}</div>{/if}
                                    {/if}
                                {/if}
                                <div class="foot">
                                    <button type="button" class="confirm obc-key obc-amber" onclick={() => selected ? nights.stay(night, selected.place) : nights.endHere(night, stop)}>
                                        {selected ? `Pin ${named(selected) ? selected.place.label : `this ${kindOf(selected)}`}` : day.pinned ? `Pin day end in ${stop.name}` : `End day in ${stop.name}`}
                                    </button>
                                </div>
                            </div>
                        {:else}
                            <button type="button" class="row" class:lone class:at={row === at} class:lit={nights.lit === stop.id} onclick={() => nights.open(stop.id)}
                                onmouseenter={() => nights.light(stop.id)} onmouseleave={() => nights.light(null)} onfocus={() => nights.light(stop.id)} onblur={() => nights.light(null)}
                                {@attach node => { if (stop.id === returnTo) { returnTo = null; node.focus(); } }}
                                aria-label={`${title}, ${lone ? near(row) : stopCounts(stop, kinds)}. Day ${night} ${duration(days[0].hours)}, day ${night + 1} ${duration(days[1].hours)}${stop === even ? '. Balanced days' : ''}`}>
                                <span class="node"></span>
                                <span class="text">
                                    <strong>{title}{#if stop === even}<em class="obc-tag">Balanced days</em>{/if}</strong>
                                    {#if lone}
                                        <small class="about">{near(row)}</small>
                                    {:else}
                                        <small class="counts">{#each counts(row.places) as { icon, count } (icon)}<span><Icon name={icon} size={13} />{count}</span>{/each}</small>
                                    {/if}
                                </span>
                                <span class="fig"><b>{length(days[0].distance)}<small>{settings.units}</small></b><small>{clock(days[0].hours)} h</small></span>
                            </button>
                        {/if}
                    </li>
                {/each}
            </ul>
        {:else}
            <p class="state" role="status" data-glide>No {kinds.length === 1 ? stayNouns[kinds[0]] : 'place to sleep'} between {settings.units} {Math.round(distanceIn(window[0] * 1000))} and {Math.round(distanceIn(window[1] * 1000))}.</p>
        {/if}
    {:else if found?.state === 'error'}
        <p class="state" role="status" data-glide>{found.message}</p>
    {:else}
        <p class="state" role="status" data-glide>Finding towns with somewhere to sleep…</p>
    {/if}
    <p class="actions" data-glide>
        {#if found?.state === 'ready' && !rows.length && found.stops.some(stop => suitable(stop, allStay).length)}
            <button type="button" class="obc-key obc-small" onclick={() => nights.setKinds(night, allStay)}>Show all kinds</button>
        {/if}
        {#if window && found?.state === 'error'}<button type="button" class="obc-key obc-small" onclick={() => nights.retry(night)}>Retry</button>{/if}
        <button type="button" class="obc-key obc-small" onclick={() => nights.pick()}><Icon name="pin" size={14} />Pick on the map</button>
        {#if day.pinned || day.split}<button type="button" class="obc-key obc-small obc-quiet" onclick={() => nights.release(night)}>Let the planner choose</button>{/if}
        <button type="button" class="obc-key obc-small obc-quiet" onclick={() => nights.join(night)}>Join with next day</button>
    </p>
</section>

<style>
    .night-seam {
        position: relative;
        color: var(--ink);
    }
    header {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        justify-content: space-between;
        gap: 8px;
        padding: 6px 0 12px;
    }
    h2 { margin: 0; font: 700 15px var(--sans); }
    ul { margin: 0; padding: 0; list-style: none; }
    /* A part that glides covers what it passes: the day list lifts it over the others. So each part is a sheet with its
       own piece of the line. A sheet reaches one pixel under the next one, so no gap shows between two that glide. */
    li, .state, .actions {
        position: relative;
        background: var(--parchment);
        box-shadow: 0 1px var(--parchment);
    }
    :is(li, .state, .actions)::before {
        content: "";
        position: absolute;
        top: 0;
        bottom: -1px;
        left: 12px;
        width: 3px;
        background: var(--day);
    }
    button {
        border: 0;
        background: none;
        color: inherit;
        font: inherit;
        cursor: pointer;
    }
    button:focus-visible, .row:has(:focus-visible) {
        outline: 2px solid var(--ink);
        outline-offset: -2px;
    }
    /* A row starts right of the line; its node stands on the line. */
    .row {
        position: relative;
        box-sizing: border-box;
        display: grid;
        grid-template-columns: minmax(0, 1fr) auto;
        column-gap: 10px;
        align-items: start;
        width: calc(100% - 15px);
        margin-left: 15px;
        padding: 7px 10px 7px 20px;
        text-align: left;
        cursor: pointer;
        transition: background-color var(--tint) var(--arrive);
    }
    button.row:hover, button.row.lit, .row.at { background: var(--tan-1); }
    .row input {
        position: absolute;
        opacity: 0;
        pointer-events: none;
    }
    .node {
        position: absolute;
        top: 14px;
        left: -6.5px;
        box-sizing: border-box;
        width: 10px;
        height: 10px;
        border: 2px solid var(--ink);
        border-radius: 50%;
        background: var(--panel);
    }
    .at > .node {
        top: 11px;
        left: -9.5px;
        width: 16px;
        height: 16px;
        border-color: var(--panel);
        background: var(--day);
        box-shadow: 0 0 0 1.5px var(--day);
    }
    strong {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 2px 8px;
        font: 700 15px/1.45 var(--sans);
        overflow-wrap: anywhere;
    }
    .lone strong, .place strong { font-weight: 600; font-size: 14px; }
    small { font-size: 13px; color: var(--ink-soft); }
    .about { display: block; overflow-wrap: anywhere; }
    .about::first-letter { text-transform: uppercase; }
    .counts {
        display: flex;
        flex-wrap: wrap;
        gap: 2px 10px;
        font-family: var(--mono);
    }
    .counts span {
        display: inline-flex;
        align-items: center;
        gap: 3px;
    }
    .text { display: flex; flex-direction: column; gap: 1px; min-width: 0; }
    em { font-style: normal; }
    .fig {
        display: grid;
        justify-items: end;
        white-space: nowrap;
    }
    .fig b { font: 700 13px/1.65 var(--mono); }
    .fig b small { margin-left: 4px; font: inherit; color: inherit; }
    .fig > small { font: 12px var(--mono); }

    /* An open stop is a frame on the line: its town, its places to sleep, and the key that ends the day there. */
    .stop {
        margin: 4px 0 4px 15px;
        border: 1px solid var(--line);
        border-radius: var(--radius-frame);
        background: var(--panel);
    }
    .stop .row { width: 100%; margin-left: 0; }
    .stop .node { left: -7.5px; }
    .stop .at > .node { left: -10.5px; }
    .head {
        display: grid;
        grid-template-columns: minmax(0, 1fr) auto;
        align-items: center;
        padding-right: 6px;
    }
    .head .row { grid-template-columns: minmax(0, 1fr); }
    /* The close key of an open stop keeps the width of a full square key. */
    .head .obc-key.obc-square { width: 38px; }
    .head > .row.at { background: none; }
    .place {
        grid-template-columns: 16px minmax(0, 1fr) auto;
        align-items: center;
        padding-left: 12px;
    }
    .place > :global(svg) { color: var(--ink-soft); }
    .place > .node { display: none; }
    /* The place under the pointer, here or on the map: lighter than the selected one. */
    .place.lit:not(.at) { background: color-mix(in srgb, var(--tan-1) 50%, transparent); }
    .place.at { box-shadow: inset 3px 0 var(--day); }
    .fold { color: var(--ink-soft); font: 600 14px var(--sans); }
    .fold > :global(svg:last-child) { color: var(--ink-faint); }
    /* Sticky inside the scrolling side panel, so the one way to confirm stays in view, over the rows that scroll under it. */
    .foot {
        position: sticky;
        bottom: 0;
        z-index: 3;
        padding: 8px 10px 10px;
        border-top: 1px solid var(--line);
        border-radius: 0 0 var(--radius-frame) var(--radius-frame);
        background: var(--panel);
    }
    .confirm {
        width: 100%;
        white-space: normal;
        overflow-wrap: anywhere;
    }
    .state {
        margin: 0;
        padding: 4px 10px 8px 35px;
        font-size: 13px;
        color: var(--ink-soft);
    }
    .actions {
        display: flex;
        flex-wrap: wrap;
        gap: 8px;
        margin: 0;
        padding: 14px 0 4px 35px;
    }
</style>
