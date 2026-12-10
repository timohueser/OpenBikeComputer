<!-- A day of the day list: where it goes, its date, its figures and its climb, with the colour of its line on the map.
     The list hangs on the line of the route: the number of the day stands on it beside the card. Its foot is the night
     that ends it, on the line under the card, as a suggestion or as the place that the rider set. The card of the open
     day has the descent too, and no foot. -->
<script lang="ts" module>
    import type { Day } from '../../lib/planner/editor';
    import type { NightChoices } from '../../lib/planner/night-stops.svelte';
    import { kindLabel, sleepIcon } from '../../lib/planner/search/presentation';
    import { stayNouns, stopCounts, suits } from '../../lib/planner/stops';
    import { distanceIn } from '../../lib/settings/format';
    import { settings } from '../../lib/settings/settings.svelte';

    /** The night that ends `day`, as the icon of its mark, its name and its sub line: the place that the rider set, else
     * the suggestion. */
    export function nightText(day: Day, nights: NightChoices): { icon: string; label: string; sub: string } {
        const pinned = day.pinned, kinds = nights.kinds(day.number);
        if (pinned) return { icon: sleepIcon(pinned.placeKind), label: pinned.label,
            sub: [pinned.placeKind && kindLabel(pinned.placeKind), pinned.locality !== pinned.label && pinned.locality].filter(Boolean).join(' · ') || `Night ${day.number}` };
        const around = nights.around(day.number);
        if (around) return { icon: 'moon', label: around.place?.place.label ?? `Sleep near ${around.stop.name}`, sub: !around.place ? stopCounts(around.stop, kinds, true)
            : `${around.stop.name} · ${around.place.off < .15 ? 'on the route' : `${distanceIn(around.place.off * 1000).toFixed(1)} ${settings.units} off the route`}` };
        const found = nights.found(day.number);
        const towns = found?.state === 'ready' ? found.stops.filter(stop => suits(stop, kinds)).length : 0;
        const wanted = kinds.length === 1 ? stayNouns[kinds[0]] : 'town with a place to sleep';
        return { icon: 'moon', label: `Night ${day.number}`, sub: found?.state === 'loading' ? 'Finding towns nearby…' : found?.state === 'error' ? 'Towns could not load'
            : towns ? `No ${wanted} near the day end · ${towns} ${towns === 1 ? 'town' : 'towns'} to choose from` : `No ${wanted} nearby` };
    }

    /** Hours on a clock, as "2:32". */
    export function clock(hours: number): string {
        const minutes = Math.round(hours * 60);
        return `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, '0')}`;
    }
</script>

<script lang="ts">
    import Icon from '../../lib/ui/Icon.svelte';
    import NightButton from './NightButton.svelte';
    import { dayColor } from '../../lib/planner/day-colors';
    import { addDays, weekdayLabel } from '../../lib/planner/layers/data-layer';
    import { dayStage, type Trip } from '../../lib/planner/editor';
    import { heightIn, heightUnit } from '../../lib/settings/format';

    let { trip, day, from, to, last = false, foot = false, flash = false, theme, ascentKnown, nights, conflict, profile, onOpen, onShowEnd, onShowConflict, onSplit }: {
        trip: Trip;
        day: Day;
        /** Where the day starts and ends: a town, or the start or the finish of the trip. */
        from: string;
        to: string;
        /** The last day of the trip: the line ends at the finish under its card. */
        last?: boolean;
        /** The card shows the night that ends the day. The last day has none, and an open night stands under its card. */
        foot?: boolean;
        /** The night lights up for a moment after the rider set it. */
        flash?: boolean;
        theme: 'light' | 'dark';
        ascentKnown: boolean;
        nights: NightChoices;
        /** The day whose overnight this day ends before. */
        conflict: number | null;
        /** The climb of the day as paths in the box `view`. */
        profile?: { line: string; area: string; view: string };
        /** Opens the day. The card of the open day has none: it is not a button, and it shows the descent. */
        onOpen?: () => void;
        /** Shows the place of a set night on the map. */
        onShowEnd?: () => void;
        onShowConflict: () => void;
        /** Makes the day two days. */
        onSplit?: () => void;
    } = $props();

    const night = $derived(nightText(day, nights));
    const stage = $derived(dayStage(trip, day));
    const height = (metres: number) => ascentKnown ? Math.round(heightIn(metres)) : '—';
</script>

{#snippet main()}
    <span class="title">
        <strong>{from}<Icon name="arrow" size={16} />{to}</strong>
        {#if stage || trip.startDate}<small>{[stage && `Stage ${stage}`, trip.startDate && weekdayLabel(addDays(trip.startDate, day.number - 1), true)].filter(Boolean).join(' · ')}</small>{/if}
        {#if onOpen}<Icon name="chevron" size={16} />{/if}
    </span>
    <span class="figures obc-figs" class:open={!onOpen}>
        <span class="obc-fig"><b>{distanceIn(day.distance * 1000).toFixed(1)}<small>{settings.units}</small></b><span>Distance</span></span>
        <span class="obc-fig"><b><Icon path="M12 5 20 19H4Z" />{height(day.ascent)}<small>{heightUnit()}</small></b><span>Climb</span></span>
        {#if !onOpen}<span class="obc-fig"><b><Icon path="M12 19 20 5H4Z" />{height(day.descent)}<small>{heightUnit()}</small></b><span>Descent</span></span>{/if}
        <span class="obc-fig"><b>{clock(day.hours)}<small>h</small></b><span>Ride time</span></span>
    </span>
    {#if profile}
        <svg class="profile" viewBox={profile.view} preserveAspectRatio="none" aria-hidden="true"><path class="area" d={profile.area} /><path class="line" d={profile.line} /></svg>
    {/if}
{/snippet}

<div class="stage" style:--day={dayColor(day.number, theme)}>
    <span class={['spine', { first: day.number === 1, last, alone: !onOpen }]} aria-hidden="true">
        <span class="node">{day.number}</span>
        {#if last}<span class="node end"><Icon name="flag" size={14} /></span>{/if}
    </span>
    <article class="day obc-frame">
        {#if onOpen}
            <button type="button" class="main" data-day={day.number} onclick={onOpen} aria-label={`Open day ${day.number}: ${from} to ${to}${stage ? `, Stage ${stage}` : ''}`}>{@render main()}</button>
        {:else}
            <div class="main">{@render main()}</div>
        {/if}
        {#if conflict !== null}
            <p class="warn"><Icon name="warning" size={16} />Ends before day {conflict}'s overnight · <button type="button" class="obc-key obc-small" onclick={onShowConflict}>Show</button></p>
        {/if}
        {#if onSplit}
            <p class="actions"><button type="button" class="obc-key obc-small obc-quiet" onclick={onSplit}>Split day</button></p>
        {/if}
    </article>
</div>
{#if foot}
    <div class="stage" style:--day={dayColor(day.number + 1, theme)}>
        <span class="spine" aria-hidden="true"><span class="node sleep" class:set={!!day.pinned}><Icon name={night.icon} size={14} /></span></span>
        <div class="night" class:set={!!day.pinned} class:flash>
            {#if day.pinned}
                <button type="button" class="text" onclick={onShowEnd}>
                    <strong>{night.label}</strong>
                    <small class="kind">{night.sub}</small>
                </button>
            {:else}
                <div class="text">
                    <strong>{night.label}</strong>
                    <small><span class="sr-only">Suggested. </span>{night.sub}</small>
                </div>
            {/if}
            <NightButton night={day.number} set={!!day.pinned} onclick={() => nights.choose(day.number)} />
        </div>
    </div>
{/if}

<style>
    /* The list hangs on the line of the route, as the trip list of the device does: a column of the line, and the card or
       the night beside it. The line reaches across the gap to the next part of the list. */
    .stage {
        display: grid;
        grid-template-columns: 26px minmax(0, 1fr);
        column-gap: 10px;
    }
    .spine {
        position: relative;
        display: flex;
        justify-content: center;
    }
    .spine::before {
        content: "";
        position: absolute;
        top: 0;
        bottom: -8px;
        width: 3px;
        background: var(--day);
    }
    .spine.first::before { top: 14px; }
    .spine.last::before { bottom: 14px; }
    /* The open day draws its own line under its card. */
    .spine.alone::before { display: none; }
    /* The day colours of both themes carry the panel colour as text. */
    .node {
        position: relative;
        display: grid;
        place-items: center;
        box-sizing: border-box;
        width: 24px;
        height: 24px;
        margin-top: 9px;
        border-radius: 50%;
        background: var(--day);
        color: var(--panel);
        font: 700 13px var(--mono);
    }
    .node.sleep {
        margin-top: 11px;
        border: 1.5px dashed var(--ink);
        background: var(--panel);
        color: var(--ink);
    }
    .node.sleep.set {
        border: 0;
        background: var(--ink);
        color: var(--panel);
    }
    .node.end {
        position: absolute;
        bottom: 0;
        margin: 0;
        border-radius: var(--radius-control);
        background: var(--ink);
    }
    .day {
        min-width: 0;
        overflow: hidden;
        color: var(--ink);
    }
    button {
        border: 0;
        background: none;
        color: inherit;
        font: inherit;
        cursor: pointer;
    }
    button:focus-visible { outline-offset: -2px; }
    .main {
        display: block;
        width: 100%;
        box-sizing: border-box;
        padding: 10px 12px 0;
        text-align: left;
        transition: background-color var(--tint) var(--arrive);
    }
    div.main { padding-bottom: 10px; }
    div.main:has(.profile) { padding-bottom: 0; }
    button.main:hover { background: var(--key-over); }
    .title {
        display: flex;
        align-items: center;
        gap: 8px;
        min-width: 0;
    }
    .title strong {
        min-width: 0;
        font: 700 16px/1.35 var(--sans);
        overflow-wrap: anywhere;
    }
    .title strong :global(svg) { margin: 0 6px -3px; }
    .title :global(svg) { flex: none; color: var(--ink-faint); }
    .title > :global(svg) { margin-left: auto; }
    small {
        font-size: 13px;
        color: var(--ink-soft);
    }
    .title small { flex: none; }
    .figures { margin-top: 8px; white-space: nowrap; }
    .figures .obc-fig { padding: 0 14px; }
    .figures .obc-fig:first-child { padding-left: 0; }
    .figures b { font-size: 18px; }
    /* Four figures share the line of the open day. */
    .figures.open .obc-fig { padding: 0 10px; }
    .figures.open .obc-fig:first-child { padding-left: 0; }
    .figures.open b { font-size: 16px; }
    .figures b :global(svg) { fill: currentColor; stroke: none; }
    /* The climb reaches the edges of the card. */
    .profile {
        display: block;
        width: calc(100% + 24px);
        height: 34px;
        margin: 10px -12px 0;
    }
    .profile .area { fill: color-mix(in srgb, var(--day) 18%, transparent); }
    .profile .line {
        fill: none;
        stroke: var(--day);
        stroke-width: 2;
        stroke-linejoin: round;
        vector-effect: non-scaling-stroke;
    }
    .warn {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 4px;
        margin: 0;
        padding: 10px 12px;
        border-top: 1px solid var(--line);
        font-size: 13px;
        color: var(--coral);
    }
    .warn :global(svg) { margin-right: 2px; }
    .actions {
        margin: 0;
        padding: 6px 8px;
        border-top: 1px solid var(--line);
    }
    .night {
        display: flex;
        align-items: center;
        gap: 10px;
        min-width: 0;
        min-height: 46px;
        border-radius: var(--radius-control);
    }
    .text {
        flex: 1;
        min-width: 0;
        text-align: left;
    }
    button.text {
        margin: -4px 0 -4px -6px;
        padding: 4px 6px;
        border-radius: var(--radius-control);
        transition: background-color var(--tint) var(--arrive);
    }
    button.text:hover { background: var(--tan-1); }
    .night strong, .night small {
        display: block;
        overflow-wrap: anywhere;
    }
    .night strong { font: 700 15px/1.3 var(--sans); }
    .night small { color: var(--ink-faint); }
    .kind::first-letter { text-transform: uppercase; }
    .flash { animation: flash 1.2s var(--arrive); }
    @keyframes flash {
        from { background: color-mix(in srgb, var(--amber) 40%, transparent); }
        to { background: transparent; }
    }
    @media (prefers-reduced-motion: reduce) {
        .flash {
            animation: none;
            background: color-mix(in srgb, var(--amber) 40%, transparent);
        }
    }
    .sr-only {
        position: absolute;
        width: 1px;
        height: 1px;
        overflow: hidden;
        clip-path: inset(50%);
        white-space: nowrap;
    }
</style>
