<script lang="ts">
    import type { Snippet } from 'svelte';
    import Card from '../../lib/ui/Card.svelte';
    import Icon from '../../lib/ui/Icon.svelte';
    import ClimbShape from './ClimbShape.svelte';
    import Figures from '../../lib/ui/Figures.svelte';
    import { hours } from '../../lib/ui/figure';
    import type { RouteSummary } from '../../lib/library/records';
    import { distanceIn, formatAlong, formatDistance, formatHeight, formatPercent } from '../../lib/settings/format';
    import { settings } from '../../lib/settings/settings.svelte';
    import { duration, orderedRoutePoints, planView, type RoutePoint, type Trip } from '../../lib/planner/editor';
    import type { RoutingLine } from '../../lib/planner/routing';
    import { selectedClimb, STEEPEST_KM, type Climb, type RouteFacts, type Waypoint } from '../../lib/planner/route-facts';
    import { kindLabel } from '../../lib/planner/search/presentation';

    /** The left card of the Route page: the numbers of the stored summary, then the days, the climbs and the waypoints
     * of the calculated line, or the routing error. A summary with no time shows "–" for it. */
    let { summary, trip, line, facts, error, changed, day = null, part, onpart, hover = $bindable(null), lead, more, foot }: {
        summary: RouteSummary | null;
        trip: Trip;
        /** The calculated line, which `facts` belongs to. */
        line?: RoutingLine;
        facts?: RouteFacts;
        error?: string;
        /** The calculated line differs from the stored summary. */
        changed: boolean;
        day?: [number, number] | null;
        /** The selected part, as shares of the line. */
        part: [number, number] | null;
        onpart: (part: [number, number] | null) => void;
        /** The stretch of the climb under the pointer, here or in the elevation row. */
        hover?: [number, number] | null;
        /** A line over the numbers. */
        lead?: string;
        /** After the numbers. */
        more?: Snippet;
        /** At the end of the card. */
        foot?: Snippet;
    } = $props();

    const total = $derived(line ? planView(trip, line).total : 0);
    const shownClimb = $derived(selectedClimb(facts, part));
    const litClimb = $derived(selectedClimb(facts, hover));
    const days = $derived(facts && facts.days.length > 1 ? facts.days : undefined);
    const chosen = $derived(days?.find(item => item.from === day?.[0] && item.to === day[1]));
    const groups = $derived(chosen ? [chosen] : facts?.days ?? []);
    const count = $derived((chosen ?? facts)?.climbs.length ?? 0);
    const ends = $derived(orderedRoutePoints(trip));
    const finish = $derived(trip.loop ? ends[0] : ends.at(-1));

    /** "km 19", or "mi 12" with miles. */
    const at = (km: number) => `${settings.units} ${Math.round(distanceIn(km * 1000))}`;
    const about = (point: RoutePoint) => point.note ? `“${point.note}”` : point.placeKind ? kindLabel(point.placeKind) : '';
    const dayTitle = (from: string | undefined, to: string | undefined) => from && to ? `${from} to ${to}` : to ? `To ${to}` : from ? `From ${from}` : '';
</script>

{#snippet pin(stop: Waypoint, detail: string)}
    <li class="stop"><span class="lead"><span class="pin">{stop.number}</span></span><span><strong>{stop.point.label}</strong>{#if detail}<small>{detail}</small>{/if}</span></li>
{/snippet}

{#snippet climbRow(climb: Climb, start: number)}
    {@const [from, to] = climb.stretch}
    {@const unlight = () => { if (litClimb === climb) hover = null; }}
    <li class="climb" class:lit={climb === litClimb}>
        <button type="button" aria-pressed={climb === shownClimb}
            onpointerenter={() => { if (!shownClimb) hover = climb.stretch; }} onpointerleave={unlight}
            onclick={() => { unlight(); onpart(shownClimb === climb ? null : climb.stretch); }} {@attach () => unlight}>
            <span class="shape">{#if line}<ClimbShape {line} {from} {to} />{/if}</span>
            <span class="about">
                <strong>
                    <span>+{formatHeight(climb.ascent)}</span>
                    <span>{formatDistance((climb.to - climb.from) * 1000)}</span>
                    <span>{formatPercent(climb.gradient, 1)} avg</span>
                </strong>
                <small>
                    <span>{formatAlong(Math.max(0, climb.from - start) * 1000)}</span>
                    {#if climb.steepest}<span>Steepest {formatDistance(STEEPEST_KM * 1000)} · {formatPercent(climb.steepest.gradient, 1)}</span>{/if}
                </small>
            </span>
        </button>
    </li>
{/snippet}

<div class="facts">
    <Card>
        {#if lead}<p class="lead-line">{lead}</p>{/if}
        <div class="numbers">
            <Figures figures={[
                { label: 'Length', text: chosen ? formatDistance(chosen.distance * 1000) : summary ? formatDistance(summary.lengthM) : '–' },
                { label: 'Climb', text: chosen ? formatHeight(chosen.ascent) : summary ? formatHeight(summary.climbM) : '–', climb: true },
                ...days ? [] : [
                    { label: 'Time moving', text: summary?.seconds ? hours(summary.seconds) : '–' },
                    { label: 'Highest point', text: summary?.highestM != null ? formatHeight(summary.highestM) : '–' },
                ],
            ]} />
        </div>
        {#if changed}<p class="note">Changed since the last save</p>{/if}
        {@render more?.()}

        {#if error}
            <p class="note" role="alert">{error}</p>
        {:else if !facts}
            <p class="note">Finding the climbs…</p>
        {:else}
            {#if days && !chosen}
                <details open={!count}>
                    <summary>Days <small>{days.length}</small><Icon name="chevron" size={16} /></summary>
                    <ol class="days">
                        {#each days as day (day.number)}
                            {@const from = day.number === 1 ? ends[0]?.label : trip.points.find(p => p.kind === 'night' && p.night === day.number - 1)?.label}
                            {@const last = day.number === days.length}
                            <li class="day">
                                <span class="lead">Day {day.number}</span>
                                <span>
                                    <strong>{dayTitle(from, last ? finish?.label : day.pinned?.label)}</strong>
                                    <small>{formatDistance(day.distance * 1000)} · {formatHeight(day.ascent)} up · {duration(day.hours)}</small>
                                </span>
                            </li>
                            {#each day.stops as stop (stop.point.id)}{@render pin(stop, about(stop.point))}{/each}
                            {#if !last}
                                <li class="sleep"><span class="lead"><span class="pin night"><Icon name="moon" size={11} /></span></span><span>{day.pinned?.label ?? 'Not chosen'}<small>Night</small></span></li>
                            {/if}
                        {/each}
                    </ol>
                </details>
            {/if}
            {#if count}
                <details open>
                    <summary>Climbs <small>{count}</small><Icon name="chevron" size={16} /></summary>
                    {#each groups as group (group.number)}
                        {#if group.climbs.length}
                            {#if days}<div class="group">Day {group.number} <small>From day start</small></div>{/if}
                            <ul class="climbs">
                                {#each group.climbs as climb (climb.from)}{@render climbRow(climb, group.from * total)}{/each}
                            </ul>
                        {/if}
                    {/each}
                </details>
            {/if}
            {#if !days && facts.stops.length}
                <h3>Waypoints</h3>
                <ol class="rows">{#each facts.stops as stop (stop.point.id)}{@render pin(stop, [about(stop.point), at(stop.km)].filter(Boolean).join(' · '))}{/each}</ol>
            {/if}
        {/if}
        {#if foot}<div class="foot">{@render foot()}</div>{/if}
    </Card>
</div>

<style>
    .facts {
        min-height: 0;
    }
    .facts > :global(section) {
        display: flex;
        flex-direction: column;
        height: 100%;
        overflow: auto;
    }
    .lead-line {
        margin: 0 0 12px;
        color: var(--ink-soft);
        font-size: 13px;
    }
    /* The foot stands at the bottom of a card that is higher than its content. */
    .foot {
        margin-top: auto;
        padding-top: 20px;
        color: var(--ink-soft);
        font-size: 12.5px;
    }
    /* Two figures in each row. */
    .numbers :global(.obc-figs) {
        display: grid;
        grid-template-columns: 1fr 1fr;
        row-gap: 14px;
    }
    .numbers :global(.obc-fig:nth-child(odd)) {
        padding-left: 0;
        border-left: 0;
    }
    h3 {
        margin: 22px 0 6px;
        font: 700 17px/1.3 var(--sans);
    }
    .note {
        margin: 12px 0 0;
        color: var(--ink-soft);
    }
    ol, ul {
        margin: 0;
        padding: 0;
        list-style: none;
    }
    li {
        display: flex;
        gap: 10px;
        align-items: flex-start;
        padding: 9px 0;
    }
    .rows > li {
        border-bottom: 1px solid var(--line);
    }
    /* One line between two days; the waypoints and the night of a day follow its title with no line. */
    .day {
        padding-bottom: 4px;
    }
    .day:not(:first-child) {
        margin-top: 5px;
        padding-top: 14px;
        border-top: 1px solid var(--line);
    }
    /* The day, the pin and the night stand in one column, so every name starts on one edge. */
    .lead {
        display: flex;
        flex: none;
        align-items: center;
        min-width: 40px;
        min-height: 20px;
        color: var(--ink-soft);
        font-size: 12.5px;
    }
    .rows .lead {
        min-width: 0;
    }
    /* The light of a climb reaches past the text, into the padding of the card. */
    .climbs {
        margin: 0 -8px;
    }
    .climb {
        padding: 0;
        border-top: 1px solid var(--line);
    }
    .climb button {
        display: flex;
        gap: 10px;
        align-items: center;
        width: 100%;
        padding: 7px 8px;
        border: 0;
        border-radius: var(--radius-control);
        background: none;
        color: var(--ink);
        text-align: left;
        transition: background-color var(--tint) var(--arrive);
    }
    /* As a place of the planner's results: one light for the pointer, the profile and the open climb. */
    .climb button:hover, .climb.lit button, .climb button[aria-pressed=true] {
        background: var(--tan-1);
    }
    .shape {
        flex: none;
        width: 48px;
        height: 34px;
        overflow: hidden;
        border-radius: 4px;
        background: color-mix(in srgb, var(--ink) 4%, var(--panel));
    }
    .about {
        display: flex;
        flex: 1;
        flex-direction: column;
        gap: 2px;
        min-width: 0;
    }
    .about strong, .about small, .group {
        display: flex;
        flex-wrap: wrap;
        gap: 2px 6px;
        justify-content: space-between;
        align-items: baseline;
        font-variant-numeric: tabular-nums;
    }
    .about strong {
        font-size: 14px;
    }
    .group {
        padding: 5px 8px;
        margin: 0 -8px;
        background: var(--parchment);
        font: 600 13px var(--sans);
    }
    .group small, summary small {
        font-weight: 400;
    }
    details {
        border-top: 1px solid var(--line);
    }
    details:first-of-type {
        margin-top: 16px;
    }
    summary {
        display: flex;
        align-items: center;
        gap: 8px;
        padding: 10px 0;
        cursor: pointer;
        font: 700 17px/1.3 var(--sans);
    }
    summary::-webkit-details-marker {
        display: none;
    }
    summary :global(svg) {
        margin-left: auto;
        color: var(--ink-soft);
    }
    details[open] summary :global(svg) {
        transform: rotate(90deg);
    }
    li > span:not(.lead) {
        display: flex;
        flex-direction: column;
        gap: 2px;
        min-width: 0;
    }
    small {
        color: var(--ink-soft);
        font-size: 12.5px;
    }
    .stop, .sleep {
        padding: 5px 0;
    }
    .rows > .stop {
        padding: 9px 0;
    }
    .stop strong {
        font-weight: 400;
    }
    .pin {
        display: grid;
        flex: none;
        place-items: center;
        width: 20px;
        height: 20px;
        border-radius: 50%;
        background: var(--rust);
        color: var(--cream);
        font: 700 11px/1 var(--sans);
    }
    .night {
        background: var(--ink);
        color: var(--panel);
    }
</style>
