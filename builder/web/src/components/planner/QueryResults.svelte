<!-- The answer of the planner search: the places with the action of "Find" on each, the stretches, or one action row for a
     change of the plan that the slots cannot hold. After an action, one line says what it changed and has "Undo". -->
<script lang="ts">
    import { tick } from 'svelte';
    import Icon from '../../lib/ui/Icon.svelte';
    import PlaceRow from './PlaceRow.svelte';
    import { asPlace, resultFacts, routeOffset } from '../../lib/planner/search/presentation';
    import { dayColor } from '../../lib/planner/day-colors';
    import type { SearchPlace, SearchState } from '../../lib/planner/search/types';
    import type { Place } from '../../lib/planner/editor';
    import { distanceIn, formatDistance } from '../../lib/settings/format';
    import { settings } from '../../lib/settings/settings.svelte';
    import { curve, rise, speed, still, unfold } from '../../lib/ui/motion';
    const tenths = (km: number) => distanceIn(km * 1000).toFixed(1);
    let { state, days, theme, selectedId, hoveredId = null, onHover, applying = false, applyError = '', action, done = '', onSelect, onApply, onAct, onUndo, onMore, onRetry, onStretch, attribution }: {
        /** The map data credit of the release. */
        attribution: string;
        /** The riding days in km, with the day numbers of the day list. */
        days: { number: number; from: number; to: number }[]; theme: 'light' | 'dark';
        state: SearchState; selectedId: string | null; hoveredId?: string | null; onHover?: (id: string | null) => void; applying?: boolean; applyError?: string;
        /** The button of the action on each place, and why it cannot apply to a place or the point that the plan has there.
         * When the rider chose the action, it is amber on the first place where it applies. */
        action?: { button: string; chosen: boolean; check: (place: SearchPlace) => { reason?: string; point?: string } };
        /** What the last action changed. */
        done?: string;
        onSelect: (place: Place) => void; onApply: () => void; onAct?: (place: SearchPlace) => unknown; onUndo?: () => void; onMore: () => void; onRetry: () => void;
        /** A stretch of the list, from and to in km of the route. */
        onStretch: (stretch: [from: number, to: number]) => void;
    } = $props();
    const answer = $derived(state.answer);
    const results = $derived(answer?.type === 'places' ? answer.results ?? [] : []);
    // A place at a day end belongs to the day that ends there.
    const dayIndex = (along: number) => { const index = days.findIndex(day => along <= day.to); return index < 0 ? days.length - 1 : index; };
    const alongs = $derived(results.flatMap(({ position }) => position ? [position.along] : []));
    // A list ranked by anything but route order would repeat its day headings.
    const grouped = $derived(!answer?.endpoint && days.length > 1 && alongs.length > 0 && alongs.length === results.length && alongs.every((along, index) => index === 0 || along >= alongs[index - 1]));
    const resultDays = $derived(grouped ? alongs.map(dayIndex) : []);
    const distanceOf = ({ position, distance }: SearchPlace) => answer?.endpoint ? { main: formatDistance(distance * 1000) } : position
        ? { main: `${settings.units} ${tenths(position.along)}`, sub: routeOffset(position.distance, true) }
        : { main: `${tenths(distance)} ${settings.units}` };
    /** The size of the list with its noun, such as "3 places", "20+ places" when the server has more, or "1 stretch". */
    const count = $derived.by(() => {
        if (answer?.type === 'stretches') return answer.stretches?.length === 1 ? '1 stretch' : `${answer.stretches?.length ?? 0} stretches`;
        if (answer?.type !== 'places') return '';
        return results.length === 1 && !answer.hasMore ? '1 place' : `${results.length}${answer.hasMore ? '+' : ''} places`;
    });
    const area = $derived(answer?.widths?.length === 1 && answer.request.where?.section
        ? `${answer.area} · within ${formatDistance(answer.widths[0] * 1000)}` : answer?.area);
    const summary = $derived(answer?.type === 'change' ? answer.description : count && `${count} found.`);
    const checks = $derived(results.map(result => action?.check(result) ?? {}));
    const lead = $derived(action?.chosen ? checks.findIndex(check => !check.reason && !check.point) : -1);
    /** Each reason once, in one line over the first place that it is for. */
    const reasons = $derived([...new Set(checks.flatMap(check => check.reason ? [check.reason] : []))].join(' '));
    const firstOff = $derived(checks.findIndex(check => check.reason));
    let list: HTMLElement | undefined;
    /** The place of the last action. Its row takes the focus when a press or "Undo" takes away the control that has it. */
    let acted = '';
    /** The row of that place, else the heading of the list. */
    function row() {
        const index = results.findIndex(result => result.source === acted);
        return index < 0 ? list?.querySelector<HTMLElement>('.result-heading') : list?.querySelectorAll<HTMLElement>('.place-row')[index];
    }
    async function act(place: SearchPlace) {
        acted = place.source;
        await onAct?.(place);
        await tick();
        if (document.activeElement === document.body) row()?.focus();
    }
    function undo() {
        onUndo?.();
        row()?.focus();
    }
    const points = $derived((answer?.changes ?? []).flatMap(change => change.points ?? (change.point ? [change.point] : []))
        .map(point => point.detail ? `${point.label}, ${point.detail}` : point.label).join(' · '));
    // The one live region of the results; the notice, the line after an action and the note show without a role so they
    // are read once.
    const announcement = $derived(state.loading && !answer ? 'Searching…' : [answer?.notice, done, summary, answer?.note].filter(Boolean).join(' '));
    /** A new answer shows as a short fade of the list, as on Explore. */
    function fade(list: HTMLElement) {
        void answer;
        if (!still()) list.animate?.({ opacity: [0.55, 1] }, { duration: speed.open, easing: curve(list, '--arrive') });
    }
</script>
<!-- The line over a list: its size, and the area that the search used, which an empty list shows too. -->
{#snippet heading(size: number)}
    {#if size || answer?.area}
        <div class="result-heading" tabindex="-1">{#if size}<h2>{#key count}<span in:rise>{count}</span>{/key}</h2>{/if}{#if area}<span>{area}</span>{/if}</div>
    {/if}
{/snippet}
<div class="results" aria-busy={state.loading} bind:this={list} {@attach fade}>
    <span class="visually-hidden" role="status">{announcement}</span>
    {#if state.loading}<div class="obc-busy busy" aria-hidden="true"></div>{/if}
    {#if state.loading && !answer}<p aria-hidden="true">Searching…</p>
    {/if}
    {#if state.error}<div class="obc-line obc-warn"><Icon name="warning" size={18} /><span role="alert">{state.error}</span><button type="button" onclick={onRetry}>Retry search</button></div>{/if}
    {#if answer}
        {#if answer.notice}<p>{answer.notice}</p>{/if}
        {#if answer.canRetry}<button type="button" class="obc-key obc-small" onclick={onRetry}>Retry interpretation</button>{/if}
        {#if answer.type === 'change'}
            <div class="action-row">
                <span class="action-icon"><Icon name="route" size={16} /></span>
                <span class="action-text"><strong>{answer.description}</strong>{#if points}<small>{points}</small>{/if}</span>
                <button type="button" class="obc-key obc-small obc-amber" disabled={applying || state.loading || !!state.error} onclick={onApply}>{applying ? 'Applying…' : 'Apply'}</button>
            </div>
            {#if applyError}<p class="obc-line obc-warn" role="alert"><Icon name="warning" size={18} />{applyError}</p>{/if}
        {:else if answer.type === 'stretches'}
            {@render heading(answer.stretches?.length ?? 0)}
            {#each answer.stretches ?? [] as stretch}<button type="button" class="stretch" onclick={() => onStretch([stretch.from, stretch.to])}>{stretch.label}<span>{settings.units} {tenths(stretch.from)}–{tenths(stretch.to)} · {tenths(stretch.to - stretch.from)} {settings.units}</span></button>{/each}
            {#if !answer.stretches?.length}<p>No matching stretch in this route data.</p>{/if}
        {:else if answer.type === 'places'}
            {#if done}<p class="done obc-line" transition:unfold>{#key done}<span in:rise>{done}</span>{/key}<button type="button" onclick={undo}>Undo</button></p>{/if}
            {#if applyError}<p class="obc-line obc-warn" role="alert"><Icon name="warning" size={18} />{applyError}</p>{/if}
            {@render heading(results.length)}
            {#each results as result, index (result.source)}
                {@const facts = resultFacts(result)}
                {#if grouped && resultDays[index] !== resultDays[index - 1]}
                    <h3 class="day-head"><span style:background={dayColor(resultDays[index] + 1, theme)}></span>Day {days[resultDays[index]].number}</h3>
                {/if}
                {#if index === firstOff}<p class="reason" id="action-reason"><Icon name="info" size={14} />{reasons}</p>{/if}
                <div class="result" class:planned={!!checks[index].point}>
                    <PlaceRow place={asPlace(result)} distance={distanceOf(result)} {facts} selected={selectedId === result.source} hovered={hoveredId === result.source} {onHover} {onSelect} />
                    {#if checks[index].point}<span class="point" in:rise>{checks[index].point}</span>
                    {:else if action}
                        {@const detail = [facts.kind, facts.locality].filter(Boolean).join(' · ')}
                        <button type="button" class="act obc-key obc-small" class:obc-amber={index === lead} aria-label="{action.button}: {[result.name, detail].filter(Boolean).join(', ')}"
                        aria-describedby={checks[index].reason ? 'action-reason' : undefined} disabled={applying || state.loading || !!state.error || !!checks[index].reason} onclick={() => act(result)}
                        onmouseenter={() => onHover?.(result.source)} onmouseleave={() => onHover?.(null)} onfocus={() => onHover?.(result.source)} onblur={() => onHover?.(null)}>{action.button}</button>{/if}
                </div>
            {:else}<p>No mapped places match this request in this package.</p>{/each}
            {#if answer.hasMore && (answer.results?.length ?? 0) < 100}<button type="button" class="more obc-key obc-small" onclick={onMore}>Show more results</button>{:else if answer.hasMore}<p>Zoom in or narrow the request to see more places.</p>{/if}
        {/if}
        {#if answer.note}<p class="note">{answer.note}</p>{/if}
        <p class="attribution"><a href="https://www.openstreetmap.org/copyright" target="_blank" rel="noreferrer">{attribution}</a> · ODbL</p>
    {/if}
</div>
<style>
    .results { padding: 6px 16px 16px; }
    /* A search that takes long dims the list that it replaces, after a moment, so a short one does not flicker. The new
       answer fades in from there. */
    .results[aria-busy="true"] > :not(.busy) { animation: dim var(--open) var(--arrive) var(--unfold) both; }
    @keyframes dim { to { opacity: .55; } }
    /* At the top of the pane as it scrolls, over the padding, so nothing moves when it shows. */
    .busy { position: sticky; top: 0; z-index: 2; margin: -6px 0 3px; }
    p { margin: 0 0 10px; color: var(--ink-soft); font-size: 13px; line-height: 1.45; overflow-wrap: anywhere; }
    .results .obc-line { margin-bottom: 12px; color: var(--ink); }
    .done span { text-wrap: balance; }
    .results > .obc-key { margin: 0 0 12px; }
    .results > .more { margin-top: 12px; }
    .result-heading { display: flex; flex-wrap: wrap; align-items: baseline; justify-content: space-between; gap: 2px 12px; padding-bottom: 6px; }
    h2 { margin: 0; color: var(--ink); font: 700 15px/1.4 var(--sans); font-variant-numeric: tabular-nums; }
    /* A box, so the new count can rise into its place. */
    h2 span { display: inline-block; }
    .result-heading > span { color: var(--ink-soft); font-size: 13px; }
    /* The negative margin covers the bleed of the rows that scroll under the heading. */
    .day-head { position: sticky; top: 0; z-index: 1; display: flex; align-items: center; gap: 8px; margin: 0 -10px; padding: 9px 10px 5px; background: var(--panel); color: var(--ink-soft); font: 600 11px/1.4 var(--sans); letter-spacing: .06em; text-transform: uppercase; }
    .day-head span { width: 8px; height: 8px; border-radius: 50%; }
    /* A row scrolled into view stays clear of the sticky day heading. */
    .results :global(.place-row) { scroll-margin-top: 30px; }
    /* A place, and its key under its distance. Its hairline keeps to the edges of the field; its tint bleeds 10 px
       past them. */
    .result { display: flex; flex-direction: column; border-top: 1px solid var(--line); transition: background-color var(--tint) var(--arrive), box-shadow var(--tint) var(--arrive); }
    .result:has(> :global(.place-row:is(:hover, .selected, .hovered))), .stretch:hover { background: var(--tan-1); box-shadow: -10px 0 var(--tan-1), 10px 0 var(--tan-1); }
    .result > :is(.act, .point) { align-self: flex-end; margin: -4px 0 10px; }
    /* A press that takes long dims the keys; a short one does not flicker. */
    .act:disabled:not([aria-describedby]) { transition: all 0s var(--open); }
    .point { color: var(--ink); font-size: 13px; font-weight: 700; }
    /* A place that is in the plan already. */
    .planned :global(.place-icon) { border-color: var(--ink); background: var(--ink); color: var(--panel); }
    .reason { display: flex; gap: 6px; margin: 8px 0 6px; }
    .reason > :global(svg) { flex: none; margin-top: 2px; color: var(--ink-soft); }
    .note { margin-top: 12px; }
    .action-row { display: flex; align-items: center; gap: 10px; margin-bottom: 10px; }
    .action-icon { display: grid; place-items: center; flex: none; box-sizing: border-box; width: 28px; height: 28px; border: 1.5px solid var(--ink); border-radius: 50%; color: var(--ink); }
    .action-text { flex: 1; min-width: 0; overflow-wrap: anywhere; }
    .action-text strong, .action-text small { display: block; }
    .action-text strong { font: 700 15px/1.4 var(--sans); }
    .action-text small { margin-top: 2px; color: var(--ink-soft); font: 400 13px/1.4 var(--sans); }
    /* A stretch: a row as a place is, with its km marks under its name. */
    .stretch { display: block; width: 100%; padding: 10px 0; border: 0; border-top: 1px solid var(--line); background: none; color: var(--ink); font: 700 15px/1.4 var(--sans); text-align: start; cursor: pointer; transition: background-color var(--tint) var(--arrive), box-shadow var(--tint) var(--arrive); }
    .stretch span { display: block; margin-top: 2px; color: var(--ink-soft); font: 400 13px/1.4 var(--sans); }
    .stretch:focus-visible, a:focus-visible { outline: 2px solid var(--ink); outline-offset: 2px; }
    .attribution { margin-top: 16px; font-size: 11px; }
    a { color: inherit; text-underline-offset: 2px; }
</style>
