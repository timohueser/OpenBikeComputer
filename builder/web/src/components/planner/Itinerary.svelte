<script lang="ts">
    import { tick, untrack } from 'svelte';
    import { fade } from 'svelte/transition';
    import Icon from '../../lib/ui/Icon.svelte';
    import DayCard from './DayCard.svelte';
    import DayLine from './DayLine.svelte';
    import NightComparison from './NightComparison.svelte';
    import NightSeam from './NightSeam.svelte';
    import type { Day, RoutePoint, Trip } from '../../lib/planner/editor';
    import { dayEnds, nightTowns } from '../../lib/planner/day-names';
    import type { NightChoices, NightPreview } from '../../lib/planner/night-stops.svelte';
    import { heightRange, profilePaths, profileSamples, sampleSlice } from '../../lib/planner/profile-data';
    import type { RoutingLine } from '../../lib/planner/routing';
    import { step } from '../../lib/planner/week';
    import { formatDistance, formatHeight } from '../../lib/settings/format';
    import { speed, still } from '../../lib/ui/motion';

    let {
        trip, line, days, theme, expandedDay, nights, conflicts, revealId, hoveredId = null, onHover,
        onToggle, onOverview, onInspect, onShowEnd, onShowConflict, onSplit, week = null, onWeek, preview = $bindable(null),
    }: {
        trip: Trip;
        /** The line of the trip, once it is calculated. */
        line?: RoutingLine;
        days: Day[];
        theme: 'light' | 'dark';
        /** Number of the open day. */
        expandedDay: number | null;
        nights: NightChoices;
        preview?: NightPreview | null;
        conflicts: [RoutePoint, RoutePoint][];
        hoveredId?: string | null;
        onHover?: (id: string | null) => void;
        /** The point whose row lights up for a moment; `night-2` lights night 2. */
        revealId: string | null;
        onToggle: (day: number) => void;
        onOverview: () => void;
        onInspect: (point: RoutePoint) => void;
        onShowEnd: (day: Day) => void;
        onShowConflict: (points: [RoutePoint, RoutePoint]) => void;
        /** Makes this day, as the list shows it, two days; none while the line of the trip is calculated. */
        onSplit?: (day: Day) => void;
        /** The week in focus of a long trip, by its first and last day: the list shows only its days. */
        week?: { start: number; end: number } | null;
        /** Moves the week to start at this day. */
        onWeek?: (start: number) => void;
    } = $props();

    let root = $state<HTMLDivElement>();
    let back = $state<HTMLButtonElement>();
    let stepper = $state<HTMLDivElement>();
    const focused = $derived(days.find(day => day.number === expandedDay));
    const weekDays = $derived(week ? days.slice(week.start - 1, week.end) : days);
    const chosen = $derived(!focused && nights.choosing && nights.choosing < days.length ? nights.choosing : null);
    const end = $derived(preview?.night === chosen ? preview : null);
    const towns = new Map<number, string>();
    const endsOf = $derived(dayEnds(trip, days.length, nightTowns(days, nights, towns).map((town, i) => end && i + 1 === chosen ? end.town : town)));
    const fromOf = (day: Day) => endsOf(day.number)[0];
    const toOf = (day: Day) => endsOf(day.number)[1];
    const samples = $derived(profileSamples(line));
    const heights = $derived(heightRange(samples));
    const profileOf = (day: Day) => samples.length
        ? { ...profilePaths(sampleSlice(samples, day.from, day.to), heights.low, heights.high), view: `${day.from * 1000} 0 ${(day.to - day.from) * 1000} 105` } : undefined;

    // A number, so that a new week object with the same days does not scroll the list.
    const weekStart = $derived(week?.start);
    $effect(() => {
        void [expandedDay, weekStart];
        tick().then(() => {
            const scroll = root?.closest('.pane-scroll');
            if (scroll) scroll.scrollTop = 0;
        });
    });

    // The list takes its new layout at once when a night or a stop opens or closes, and moves only by transform and
    // opacity, which stay smooth while the map moves. The parts with `data-glide` that stay glide from where they stood
    // to their new places; a part that leaves fades where it stood. `hold` takes the places before the change. The panel
    // above the list changes with the night, so the page calls `hold` before any of it moves; the first call counts.
    let stood = new Map<Element, number>();
    const glides = new WeakMap<Element, Animation>();
    const parts = () => [...root?.querySelectorAll<HTMLElement>('[data-glide]') ?? []];
    export function hold() {
        if (stood.size) return;
        stood = new Map(parts().map(part => [part, part.getBoundingClientRect().top]));
        // After the list has its new layout, scroll position and focus, and before it shows.
        requestAnimationFrame(glide);
    }
    // A stop that opens or closes, and the stops that arrive, move the parts under them.
    $effect.pre(() => {
        void [nights.stopId, chosen !== null && nights.found(chosen)?.state];
        untrack(hold);
    });
    function glide() {
        const from = stood, top = root?.getBoundingClientRect().top ?? 0;
        stood = new Map();
        if (!from.size || still()) return;
        // A part that leaves is inert. Out of the flow, it lets the parts that stay close its gap.
        for (const part of parts()) {
            const was = from.get(part);
            Object.assign(part.style, part.inert && was !== undefined ? { position: 'absolute', top: `${was - top}px`, width: `${part.offsetWidth}px` } : { position: '', top: '', width: '' });
        }
        for (const part of parts()) {
            glides.get(part)?.cancel();
            const was = from.get(part), by = part.inert || was === undefined ? 0 : was - part.getBoundingClientRect().top;
            // A part that glides passes over the others.
            part.style.zIndex = by ? '4' : '';
            if (!by) continue;
            const move = part.animate([{ transform: `translateY(${by}px)` }, { transform: 'none' }], { duration: speed.unfold, easing: getComputedStyle(part).getPropertyValue('--arrive') });
            move.onfinish = () => part.style.zIndex = '';
            glides.set(part, move);
        }
    }
    const ms = (duration: number) => still() ? 0 : duration;

    // The day list keeps its scroll position under an open night; a night opened from an open day returns to the top of
    // the list, as leaving the day does. The night opens at the top. A closed night gives the focus back to the button
    // that opens it.
    let wasNight: number | null = null, wasDay: number | null = null, listTop = 0;
    $effect.pre(() => {
        const next = nights.choosing, day = expandedDay;
        untrack(() => {
            const was = wasNight, fromDay = wasDay !== null;
            wasNight = next;
            wasDay = day;
            if (was === next) return;
            const scroll = root?.closest('.pane-scroll');
            if (was === null) listTop = fromDay ? 0 : scroll?.scrollTop ?? 0;
            tick().then(() => {
                if (next !== null) {
                    if (scroll) scroll.scrollTop = 0;
                    back?.focus({ preventScroll: true });
                } else if (!focused) {
                    if (scroll) scroll.scrollTop = listTop;
                    root?.querySelector<HTMLElement>(`[data-night="${was}"]`)?.focus();
                }
            });
        });
    });

    /** Opens a day. The focus goes to the arrow of the next day, or of the day before on the last day, when the control
     * that had it is gone or disabled. */
    async function openDay(day: number) {
        onToggle(day);
        await tick();
        const arrows = [...stepper?.querySelectorAll('button') ?? []].filter(arrow => !arrow.disabled);
        if (!arrows.some(arrow => arrow === document.activeElement)) arrows.at(-1)?.focus({ preventScroll: true });
    }

    async function overview() {
        const day = expandedDay;
        onOverview();
        await tick();
        root?.querySelector<HTMLElement>(`[data-day="${day}"]`)?.focus();
    }

    function conflictOf(day: number) {
        return conflicts.find(([, after]) => after.night === day) ?? null;
    }
</script>

{#if week && chosen === null}
    <nav class="week" aria-label="Week">
        <button type="button" class="obc-key obc-small obc-square" aria-label="7 days back" disabled={week.start === 1} onclick={() => onWeek?.(step(days.length, week.start, -7))}><Icon path="m15 5-7 7 7 7" size={16} /></button>
        <strong>Days {week.start}–{week.end}</strong>
        <span>{formatDistance(weekDays.reduce((sum, day) => sum + day.distance, 0) * 1000)}{line?.unknownElevationKm === 0 ? ` · ↑ ${formatHeight(weekDays.reduce((sum, day) => sum + day.ascent, 0))}` : ''}</span>
        <button type="button" class="obc-key obc-small obc-square" aria-label="7 days on" disabled={week.end === days.length} onclick={() => onWeek?.(step(days.length, week.start, 7))}><Icon name="chevron" size={16} /></button>
    </nav>
{/if}
{#if focused}
    <nav class="day-nav" aria-label="Day navigation" style:top={week ? '50px' : undefined}>
        <button type="button" class="obc-key obc-small" onclick={overview}><Icon name="back" size={14} />All days</button>
        <div class="stepper" bind:this={stepper}>
            <button type="button" class="obc-key obc-small obc-square" aria-label="Previous day" disabled={focused.number === 1} onclick={() => openDay(focused.number - 1)}><Icon path="m15 5-7 7 7 7" size={16} /></button>
            <strong>Day {focused.number} of {days.length}</strong>
            <button type="button" class="obc-key obc-small obc-square" aria-label="Next day" disabled={focused.number === days.length} onclick={() => openDay(focused.number + 1)}><Icon name="chevron" size={16} /></button>
        </div>
    </nav>
{:else if chosen !== null}
    {@const day = days[chosen - 1]}
    <nav class="day-nav night-nav" aria-label="Night navigation">
        <button type="button" class="obc-key obc-small" bind:this={back} onclick={() => nights.choose(null)}><Icon name="back" size={14} />All days</button>
        <span class="end" aria-live="polite">
            <strong>{end?.town ?? toOf(day)}</strong>
            <small>{end ? 'Preview' : day.pinned ? 'Pinned' : day.split ? 'Day end set' : 'Suggested'}</small>
        </span>
        <NightComparison days={(end?.days ?? days).slice(chosen - 1, chosen + 1)} ends={endsOf} {samples} {theme}
            approximate={(end?.off ?? 0) >= .15} onOpen={openDay} />
    </nav>
{:else if nights.campsites}
    <div class="keep obc-frame">
        <p id="keep-campsites"><strong>{nights.campsites} {nights.campsites === 1 ? 'campsite' : 'campsites'} suggested</strong></p>
        <button type="button" class="obc-key obc-small obc-amber" aria-describedby="keep-campsites" onclick={() => nights.keepCampsites()}>{nights.campsites === 1 ? 'Keep it' : nights.campsites === 2 ? 'Keep both' : `Keep all ${nights.campsites}`}</button>
    </div>
{/if}
<div class="itinerary" bind:this={root}>
    {#if focused}
        {@const conflict = conflictOf(focused.number)}
        <DayCard {trip} day={focused} from={fromOf(focused)} to={toOf(focused)} {theme} ascentKnown={line?.unknownElevationKm === 0} {nights}
            conflict={conflict ? conflict[0].night! : null} profile={profileOf(focused)} onShowConflict={() => conflict && onShowConflict(conflict)} onSplit={onSplit && (() => onSplit(focused))} />
        <DayLine {trip} {line} day={focused} {days} from={fromOf(focused)} {theme} {nights} {revealId} {hoveredId} {onHover} {onInspect} onShowEnd={() => onShowEnd(focused)} />
    {:else if chosen !== null}
        {#key chosen}
            <NightSeam {trip} {line} day={days[chosen - 1]} {theme} {nights} {hoveredId} {onHover} onEnd={value => preview = value} />
        {/key}
    {:else}
        {#each weekDays as day (day.number)}
            {@const conflict = conflictOf(day.number)}
            <div class="slot" data-glide in:fade={{ duration: ms(speed.open) }} out:fade={{ duration: ms(speed.tint) }}>
                <DayCard {trip} {day} from={fromOf(day)} to={toOf(day)} last={day.number === days.length} foot={day.number !== days.length} flash={revealId === `night-${day.number}`}
                    {theme} ascentKnown={line?.unknownElevationKm === 0} {nights} conflict={conflict ? conflict[0].night! : null} profile={profileOf(day)}
                    onOpen={() => openDay(day.number)} onShowEnd={() => onShowEnd(day)} onShowConflict={() => conflict && onShowConflict(conflict)} />
            </div>
        {/each}
    {/if}
</div>

<style>
    .day-nav {
        position: sticky;
        top: 0;
        z-index: 2;
        display: flex;
        justify-content: space-between;
        align-items: center;
        gap: 8px;
        padding: 2px 16px 14px;
        background: var(--parchment);
    }
    /* Under an open night the search and the preferences leave: the night starts at the top of the side panel. */
    .night-nav { padding: 14px 16px 6px; flex-wrap: wrap; z-index: 5; }
    .end { display: flex; flex: 1; min-width: 0; gap: 8px; align-items: baseline; justify-content: end; }
    .end strong { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    .end small { flex: none; font-size: 13px; color: var(--ink-soft); }
    .week {
        position: sticky;
        top: 0;
        z-index: 2;
        display: flex;
        align-items: center;
        gap: 8px;
        height: 50px;
        padding: 0 16px 6px;
        box-sizing: border-box;
        background: var(--parchment);
        font-size: 13px;
    }
    .week strong, .stepper strong { font: 600 14px var(--sans); }
    .week span { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--ink-soft); }
    .stepper { display: flex; align-items: center; gap: 8px; }
    /* The arrows of the week and of a day keep the width of a full square key. */
    nav .obc-key.obc-square { width: 38px; }
    .stepper strong { color: var(--ink-soft); font-weight: 400; }
    .keep { display: flex; align-items: center; gap: 12px; margin: 0 16px 14px; padding: 10px 12px; }
    .keep p { flex: 1; min-width: 0; margin: 0; }
    .keep strong { font: 600 14px/1.3 var(--sans); }

    .itinerary {
        position: relative;
        display: flex;
        flex-direction: column;
        gap: 8px;
        padding: 0 16px 16px;
    }
    /* A card glides over a card that leaves. */
    .slot { position: relative; z-index: 1; display: flex; flex-direction: column; gap: 8px; }
    .slot:global([inert]) { z-index: 0; }
</style>
