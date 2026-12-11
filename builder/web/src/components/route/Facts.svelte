<script lang="ts">
    import type { Snippet } from 'svelte';
    import Card from '../../lib/ui/Card.svelte';
    import Icon from '../../lib/ui/Icon.svelte';
    import ClimbShape from './ClimbShape.svelte';
    import Figures from '../../lib/ui/Figures.svelte';
    import { hours } from '../../lib/ui/figure';
    import { townName } from '../../lib/planner/point-names';
    import type { RouteSummary } from '../../lib/library/records';
    import { distanceIn, formatAlong, formatDistance, formatHeight, formatPercent } from '../../lib/settings/format';
    import { settings } from '../../lib/settings/settings.svelte';
    import { duration, orderedRoutePoints, planView, type RoutePoint, type Trip } from '../../lib/planner/editor';
    import { profileHeightAt, profileSamples } from '../../lib/planner/profile-data';
    import type { RoutingLine } from '../../lib/planner/routing';
    import { STEEPEST_KM, type Climb, type RouteFacts, type Waypoint } from '../../lib/planner/route-facts';
    import { kindLabel } from '../../lib/planner/search/presentation';

    /** The left card of the Route page: the numbers of the stored summary, then the days, the climbs and the waypoints
     * of the calculated line, or the routing error. A climb that is the selected part of the page is open. A summary with
     * no time shows "–" for it. */
    let { summary, trip, line, facts, error, changed, part, onpart, hover = $bindable(null), lead, more, foot }: {
        summary: RouteSummary | null;
        trip: Trip;
        /** The calculated line, which `facts` belongs to. */
        line?: RoutingLine;
        facts?: RouteFacts;
        error?: string;
        /** The calculated line differs from the stored summary. */
        changed: boolean;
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
    const stretch = (climb: Climb): [number, number] => [climb.from / total, climb.to / total];
    const climbIn = (wanted: [number, number] | null) =>
        wanted ? facts?.climbs.find(climb => stretch(climb).every((end, i) => Math.abs(end - wanted[i]) < 1e-9)) : undefined;
    const shownClimb = $derived(climbIn(part));
    const litClimb = $derived(climbIn(hover));
    const days = $derived(facts && facts.days.length > 1 ? facts.days : undefined);
    const ends = $derived(orderedRoutePoints(trip));
    const finish = $derived(trip.loop ? ends[0] : ends.at(-1));

    /** "km 19", or "mi 12" with miles. */
    const at = (km: number) => `${settings.units} ${Math.round(distanceIn(km * 1000))}`;
    const grade = (climb: Climb) => formatPercent(climb.gradient);
    const about = (point: RoutePoint) => point.note ? `“${point.note}”` : point.placeKind ? kindLabel(point.placeKind) : '';
    const dayTitle = (from: string | undefined, to: string | undefined) => from && to ? `${from} to ${to}` : to ? `To ${to}` : from ? `From ${from}` : '';
</script>

{#snippet pin(stop: Waypoint, detail: string)}
    <li class="stop"><span class="lead"><span class="pin">{stop.number}</span></span><span><strong>{stop.point.label}</strong>{#if detail}<small>{detail}</small>{/if}</span></li>
{/snippet}

{#snippet climbRow(climb: Climb)}
    {@const [from, to] = stretch(climb)}
    {@const unlight = () => { if (hover?.[0] === from && hover[1] === to) hover = null; }}
    <!-- A row that goes under the pointer, such as when Escape closes the climb, gets no `pointerleave`. -->
    <li class="climb" class:lit={climb === litClimb}>
        <button type="button" aria-current={climb === shownClimb || undefined}
            onpointerenter={() => hover = [from, to]} onpointerleave={unlight}
            onclick={() => { unlight(); onpart([from, to]); }} {@attach () => unlight}>
            <span class="shape">{#if line}<ClimbShape {line} {from} {to} />{/if}</span>
            <span class="about">
                <span class="head">
                    <strong>{#await townName(climb.top)}Climb{:then name}{name ? `To ${name}` : 'Climb'}{/await}</strong>
                    <span class="grade">{grade(climb)}</span>
                </span>
                <small>{at(climb.from)} · {formatDistance((climb.to - climb.from) * 1000)} · {formatHeight(climb.ascent)} up</small>
            </span>
        </button>
    </li>
{/snippet}

{#snippet climbList(climbs: Climb[])}
    <h3>Climbs</h3>
    <ul class="climbs">{#each climbs as climb (climb.from)}{@render climbRow(climb)}{/each}</ul>
{/snippet}

{#snippet climbCard(climb: Climb, line: RoutingLine)}
    {@const top = profileHeightAt(climb.to / total, profileSamples(line))}
    <button type="button" class="obc-key obc-small obc-quiet back" onclick={() => onpart(null)}><Icon name="back" size={16} />Climbs</button>
    {#await townName(climb.top)}
        <h3 class="climb-name">Climb</h3>
    {:then name}
        <h3 class="climb-name">{name ? `To ${name}` : 'Climb'}</h3>
    {/await}
    <p class="note">{formatAlong(climb.from * 1000)} to {formatAlong(climb.to * 1000)}</p>
    <div class="numbers">
        <Figures figures={[
            { label: 'Length', text: formatDistance((climb.to - climb.from) * 1000) },
            { label: 'Climb', text: formatHeight(climb.ascent), climb: true },
            { label: 'Mean grade', text: grade(climb) },
            { label: `Steepest ${formatDistance(STEEPEST_KM * 1000)}`, text: formatPercent(climb.steepest) },
            { label: 'Top', text: top === null ? '–' : formatHeight(top) },
        ]} />
    </div>
    {#if facts && facts.climbs.length > 1}{@render climbList(facts.climbs)}{/if}
{/snippet}

<div class="facts">
    <Card>
        {#if shownClimb && line}
            {@render climbCard(shownClimb, line)}
        {:else}
            {#if lead}<p class="lead-line">{lead}</p>{/if}
            <div class="numbers">
                <Figures figures={[
                    { label: 'Length', text: summary ? formatDistance(summary.lengthM) : '–' },
                    { label: 'Climb', text: summary ? formatHeight(summary.climbM) : '–', climb: true },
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
            {:else if days}
                <h3>Days</h3>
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
                {#if facts.climbs.length}{@render climbList(facts.climbs)}{/if}
            {:else}
                {#if facts.climbs.length}{@render climbList(facts.climbs)}{/if}
                {#if facts.stops.length}
                    <h3>Waypoints</h3>
                    <ol class="rows">{#each facts.stops as stop (stop.point.id)}{@render pin(stop, [about(stop.point), at(stop.km)].filter(Boolean).join(' · '))}{/each}</ol>
                {/if}
            {/if}
            {#if foot}<div class="foot">{@render foot()}</div>{/if}
        {/if}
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
        gap: 12px;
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
    .climb button:hover, .climb.lit button, .climb button[aria-current] {
        background: var(--tan-1);
    }
    .shape {
        flex: none;
        width: 52px;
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
    .head {
        display: flex;
        gap: 8px;
        align-items: baseline;
        justify-content: space-between;
    }
    .head strong {
        font-weight: 600;
        overflow-wrap: anywhere;
    }
    .grade {
        flex: none;
        font: 700 14px var(--mono);
        font-variant-numeric: tabular-nums;
    }
    .back {
        align-self: flex-start;
        margin-left: -6px;
    }
    .climb-name {
        margin: 10px 0 0;
        padding: 0;
        border: 0;
        color: var(--ink);
        font: 700 17px/1.3 var(--sans);
    }
    .climb-name + .note {
        margin: 2px 0 14px;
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
