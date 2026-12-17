<script lang="ts">
    import type { ComponentProps, Snippet } from 'svelte';
    import GradeColumns from './GradeColumns.svelte';
    import PlanTotals from './PlanTotals.svelte';
    import Surface from './PlannerSurface.svelte';
    import Check from '../../lib/ui/Check.svelte';
    import Segmented from '../../lib/ui/Segmented.svelte';
    import Icon from '../../lib/ui/Icon.svelte';
    import Lanes from '../../lib/ui/Lanes.svelte';
    import SelectedPart from '../../lib/ui/SelectedPart.svelte';
    import { gradeBand, gradeBands, gradeThresholds, profileGrades } from '../../lib/planner/grade-data';
    import { dayColor } from '../../lib/planner/day-colors';
    import { formatPart, heightRange, profileAscent, profileDigits, profileHeightAt, profilePaths, profileSamples, sampleIndex, sampleSlice } from '../../lib/planner/profile-data';
    import type { RoutingLine, Surface as SurfaceKind } from '../../lib/planner/routing';
    import type { Day } from '../../lib/planner/editor';
    import { profileZoom } from '../../lib/planner/profile-zoom.svelte';
    import { axisLeft, axisProgress } from '../../lib/planner/profile-axis';
    import { wordsOf, type BikeType } from '../../lib/planner/riding-profiles';
    import { sleepIcon } from '../../lib/planner/search/presentation';
    import { distanceIn, formatDistance, formatPercent, heightIn, heightUnit } from '../../lib/settings/format';
    import { settings } from '../../lib/settings/settings.svelte';
    type ProfileDay = Pick<Day, 'number' | 'from' | 'to' | 'pinned' | 'split'>;

    let {
        lineData, total, days, bike, singleRoute = true, theme = 'light', activeNight, focus = null, height = 280, open = true,
        totals = null, onToggle, onNight, onDayEndDrag, onHover, strip, part = null, onPart, marker = null, surface = $bindable(),
        week = null, tripStrip, stageOf, dayRoute,
    }: {
        /** Route length in km. */
        lineData?: RoutingLine;
        total: number;
        days: ProfileDay[];
        stageOf?: (day: ProfileDay) => number | undefined;
        /** The places where a day starts and ends, by its number, for the rail over the plot. */
        dayRoute?: (day: number) => [from: string, to: string];
        singleRoute?: boolean;
        /** The activity of the plan. */
        bike?: BikeType;
        theme?: 'light' | 'dark';
        activeNight: number;
        /** The open day. The profile stays on the trip, with the other days quiet, until the rider chooses the day in the
         * range switch. */
        focus?: { from: number; to: number; label: string } | null;
        height?: number;
        /** A closed drawer shows its figures and the key that opens it. */
        open?: boolean;
        /** The totals of the whole plan, whatever stretch the profile shows. */
        totals?: ComponentProps<typeof PlanTotals> | null;
        onToggle: () => void;
        onNight: (night: number) => void;
        onDayEndDrag: (night: number, progress: number) => void;
        onHover: (progress: number | null) => void;
        /** A data layer strip for the shown stretch, as route progress, and the hover callback. */
        strip?: Snippet<[number, number, (progress: number | null) => void]>;
        /** The selected part, as route progress. The profile shows the share of it in the shown stretch. */
        part?: [number, number] | null;
        onPart?: (part: [number, number] | null) => void;
        /** The place on the route under the pointer on the map, as route progress. */
        marker?: number | null;
        /** The surface that the rider points at in the surface legend. */
        surface?: SurfaceKind;
        /** The week in focus of a long trip: its days, and its stretch as route progress. The profile then shows
         * the week, and has a range switch only while a day is open. */
        week?: { start: number; end: number; from: number; to: number } | null;
        /** The strip of all days, under the title row while there is a week. */
        tripStrip?: Snippet;
    } = $props();

    /** The drawer height counts one title row: its top padding, the row of figures and the gap under it. A wrapped title
     * row takes its height from the map, so the plot keeps its size. */
    const HEAD_PX = 64;
    const bodyId = $props.id(), partId = `${bodyId}-part`;
    const foldName = $derived(open ? 'Hide the profile' : 'Show the profile');
    const steps = `steps at ${gradeThresholds.slice(0, -1).join(', ')} and ${gradeThresholds.at(-1)} %`;
    const bodyHeight = $derived(height - HEAD_PX);
    // The open day that the rider chose to see alone. Another day, and the same day when it opens again, show the trip.
    let chosen = $state<string>();
    $effect.pre(() => { if (focus?.label !== chosen) chosen = undefined; });
    const alone = $derived(focus && chosen === focus.label ? focus : null);
    const zoom = profileZoom(() => alone ?? week ?? { from: 0, to: 1 }, () => part, () => lineData);
    const shown = $derived(zoom.shown);
    const samples = $derived(profileSamples(lineData));
    const known = $derived(samples.flatMap(s => s.height === null ? [] : [s.height]));
    const { low, high } = $derived(heightRange(zoom.active ? sampleSlice(samples, shown.from, shown.to) : samples));
    const paths = $derived(profilePaths(samples, low, high));
    // A route of one day is that day, in the colour of the route on the map.
    const parts = $derived<ProfileDay[]>(days.length ? days : [{ number: 1, from: 0, to: 1, pinned: undefined }]);
    // Each day draws only its own samples; its svg clips them to the day.
    const dayPaths = $derived(parts.map(day => profilePaths(sampleSlice(samples, day.from, day.to), low, high)));
    let pointer = $state<number | null>(null);
    let gradeChoice = $state<boolean | null>(null);
    const showGrade = $derived(gradeChoice ?? singleRoute);
    const grades = $derived(profileGrades(samples, total));
    const color = (band: number) => theme === 'dark' ? gradeBands[band].dark : gradeBands[band].color;
    let plot = $state<HTMLDivElement>(), plotWidth = $state(0), readoutWidth = $state(0);
    let drag = $state<{ night: number; progress: number; startX: number; moved: boolean } | null>(null);
    let body = $state<HTMLDivElement>();
    let rows = $state<HTMLDivElement>();
    let content = $state<HTMLDivElement>();
    // More content below the visible part shows as a fade at the bottom edge.
    let more = $state(false), searched = $state(false);
    function measure() { if (body) more = body.scrollTop + body.clientHeight < body.scrollHeight - 1; }
    $effect(() => {
        if (!body || !content) return;
        const observer = new ResizeObserver(measure);
        observer.observe(body);
        observer.observe(content);
        return () => observer.disconnect();
    });

    const origin = $derived(alone?.from ?? 0);
    const quiet = (day: ProfileDay) => !!focus && day.number !== activeNight;
    const span = $derived(Math.max(1e-6, shown.to - shown.from));
    const shownDays = $derived(parts.flatMap((day, i) => day.to > shown.from && day.from < shown.to ? [{ day, paths: dayPaths[i] }] : []));
    // The pointer in the profile, else the pointer on the map while it is in the shown stretch.
    const at = $derived(pointer ?? marker);
    const hover = $derived(at !== null && at >= shown.from && at <= shown.to ? at : null);
    const hoverHeight = $derived(hover === null ? null : profileHeightAt(hover, samples));
    const hoverIndex = $derived(hover === null ? -1 : Math.max(0, sampleIndex(samples, hover) - 1));
    const hoverGrade = $derived(grades[hoverIndex] ?? null);
    const hoverPushing = $derived(lineData?.edges.pushing?.[hoverIndex]);
    const words = $derived(wordsOf(bike));
    const hoverDay = $derived(hover === null || days.length < 2 ? undefined : days.find(day => hover <= day.to) ?? days.at(-1));
    // The readout stands beside the pointer, on its left where the plot ends.
    const readoutLeft = $derived.by(() => {
        const x = share(hover ?? 0) * plotWidth;
        return x + 10 + readoutWidth <= plotWidth ? x + 10 : Math.max(0, x - 10 - readoutWidth);
    });
    const precision = $derived(profileDigits(span * total * 1000));
    const ticks = $derived([0, .25, .5, .75, 1].map(t => ({ at: t,
        label: `${distanceIn((shown.from + t * span - origin) * total * 1000).toFixed(precision)} ${settings.units}` })));
    const endAt = (day: ProfileDay) => drag?.night === day.number ? drag.progress : day.to;
    const startAt = (day: ProfileDay) => drag?.night === day.number - 1 ? drag.progress : day.from;
    const share = (progress: number) => Math.min(1, Math.max(0, (progress - shown.from) / span));
    /** The row of a height in the box of the plot, as a share of its height. */
    const top = (metres: number) => (105 - (metres - low) / (high - low) * 100) / 112;
    const seen = $derived<[number, number] | null>(part && part[1] > shown.from && part[0] < shown.to ? [Math.max(part[0], shown.from), Math.min(part[1], shown.to)] : null);
    // From the start of the open day, as the ticks and the readout.
    const partText = $derived(seen ? formatPart((seen[0] - origin) * total * 1000, (seen[1] - origin) * total * 1000,
        known.length ? profileAscent(seen[0], seen[1], lineData) : null) : '');
    // The day ends inside the shown stretch; with none inside, the nearest one on each side sits at the edge so it can still be dragged in.
    const handles = $derived.by(() => {
        const ends = days.slice(0, -1).map(day => ({ day, at: endAt(day) }));
        const inside = ends.filter(end => end.at >= shown.from && end.at <= shown.to).map(end => ({ ...end, left: axisLeft(shown, end.at) }));
        if (inside.length || zoom.active) return inside;
        const before = ends.filter(end => end.at < shown.from).at(-1);
        const after = ends.find(end => end.at > shown.to);
        return [...(before ? [{ ...before, left: '0%' }] : []), ...(after ? [{ ...after, left: '100%' }] : [])];
    });

    function progressAt(event: PointerEvent) {
        const box = plot!.getBoundingClientRect();
        return axisProgress(shown, event.clientX - box.left, box.width);
    }

    function track(event: PointerEvent) {
        if (!drag || (!drag.moved && Math.abs(event.clientX - drag.startX) <= 4)) return;
        const day = days[drag.night - 1];
        drag.progress = Math.max(day.from + .005, Math.min(days[drag.night].to - .005, progressAt(event)));
        drag.moved = true;
        pointer = drag.progress;
        onHover(pointer);
    }

    /** The pointer of `Lanes`; while a day end is dragged, `track` moves it. */
    function point(at: number | null) {
        if (drag) return;
        inspect(at === null ? null : shown.from + at * span);
    }

    function select(next: [number, number] | null) {
        if (next) searched = true;
        onPart?.(next && [shown.from + next[0] * span, shown.from + next[1] * span]);
    }

    function inspect(progress: number | null) {
        pointer = progress;
        onHover(progress);
    }

    function press(event: PointerEvent, day: ProfileDay) {
        if (event.button !== 0) return;
        event.preventDefault();
        (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
        drag = day.pinned ? null : { night: day.number, progress: day.to, startX: event.clientX, moved: false };
        if (day.pinned) onNight(day.number);
    }

    function release(cancelled = false) {
        if (!drag) return;
        const { night, progress, moved } = drag;
        drag = null;
        inspect(null);
        if (cancelled) return;
        if (moved) onDayEndDrag(night, progress);
        else onNight(night);
    }
</script>

<section class="elevation" class:open aria-label="Elevation profile">
    <div class="title">
        {#if totals}<PlanTotals {...totals} />{/if}
        {#if open}
            {#if focus}<Segmented compact label="Profile range" value={alone ? 'day' : 'route'} onChange={value => chosen = value === 'day' ? focus?.label : undefined}
                options={[{ value: 'day', label: focus.label }, { value: 'route', label: week ? `Days ${week.start}–${week.end}` : 'Whole route' }]} />{/if}
            {#if seen}
                <!-- Clear leaves the document, so the focus goes to the profile. -->
                <SelectedPart {zoom} id={partId} text={partText} onclear={() => { select(null); rows?.querySelector<HTMLElement>('[role="slider"]')?.focus(); }} />
            {/if}
            <!-- The ramp takes the room that is left; where it is short, the steps go first. -->
            <span class="ramp-room" class:filled={showGrade}>
                {#if showGrade}
                    <span class="ramp">
                        <Icon name="triangle-down" size={10} />Down
                        <span class="chips" role="img" aria-label="Grade colours: teal to navy for descents, yellow to dark red for climbs, darker is steeper">
                            {#each gradeBands.slice(0, -1) as _, band (band)}<i style:background={color(band)}></i>{/each}
                        </span>
                        Up<Icon name="triangle-up" size={10} />
                        <span class="steps">{steps}</span>
                    </span>
                {/if}
            </span>
            <Check label="Grade" bind:checked={() => showGrade, value => gradeChoice = value} />
        {/if}
        <!-- Named for what it does: a key with `aria-expanded` would show as held down. -->
        <button type="button" class="fold obc-key obc-small obc-square" aria-label={foldName} title={foldName} aria-controls={bodyId} onclick={onToggle}><Icon name="down" size={16} /></button>
    </div>
    {#if open && week}{@render tripStrip?.()}{/if}
    {#if open}
    <!-- Scrolls when the strips do not fit, so they never cover the line below the drawer. -->
    <div class="body" id={bodyId} class:more style:height={`${bodyHeight}px`} bind:this={body} onscroll={measure}><div class="content" bind:this={content}>
    {#if !known.length}<p class="unavailable">Elevation unavailable</p>{/if}
    {#if days.length > 1}
        <!-- The days over the plot. A night is the handle of its day end, to drag along the route. -->
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="rail" onpointermove={track} onpointerup={() => release()} onpointercancel={() => release(true)}>
            {#each shownDays as { day } (day.number)}
                {@const [from, to] = dayRoute?.(day.number) ?? []}
                <div class="leg" class:after-night={day.number > 1} class:before-night={day.number < days.length}
                    style:left={`${share(startAt(day)) * 100}%`} style:width={`${(share(endAt(day)) - share(startAt(day))) * 100}%`}
                    style:--day-color={quiet(day) ? 'var(--quiet)' : dayColor(day.number, theme)}>
                    <b>{day.number}</b>
                    <span>{#if from || to}{from} <i>→</i> {to}{:else}Day {day.number}{/if}</span>
                    <em>{formatDistance((endAt(day) - startAt(day)) * total * 1000)}</em>
                </div>
            {/each}
            {#each handles as { day, left } (day.number)}
                <button
                    type="button"
                    class="handle"
                    class:pinned={day.pinned}
                    class:moved={day.split}
                    class:active={activeNight === day.number}
                    style:left={left}
                    title={day.pinned ? 'Change overnight stop' : 'Choose an overnight stop or drag to move the day end'}
                    aria-label={`Day ${day.number} ends here${day.pinned ? ', pinned' : day.split ? ', moved by you' : ', suggested'}. Choose an overnight stop.`}
                    onpointerdown={(event) => press(event, day)}
                    onclick={(event) => { if (event.detail === 0) onNight(day.number); }}
                ><Icon name={day.pinned ? sleepIcon(day.pinned.placeKind) : 'moon'} size={12} /></button>
            {/each}
        </div>
    {/if}
    {#snippet profile()}
    <div class="plot" bind:this={plot} bind:clientWidth={plotWidth}>
        <span class="height" style:top="5%">{Math.round(heightIn(high))} {heightUnit()}</span>
        <span class="height" style:top="94%">{Math.round(heightIn(low))} {heightUnit()}</span>
        <svg viewBox={`${shown.from * 1000} 0 ${span * 1000} 112`} preserveAspectRatio="none"
            role="img" aria-label={`${alone?.label ?? 'Route'} elevation profile. Distances start at ${origin > 0 ? 'the day start' : 'the route start'}.`}>
            {#if showGrade}
                <GradeColumns {samples} {grades} area={paths.area} from={shown.from} to={shown.to} width={plotWidth} dark={theme === 'dark'} />
                <path d={paths.line} class="line" />
            {:else}
                {#each shownDays as { day, paths: own } (day.number)}
                    <svg x={day.from * 1000} width={Math.max(0, day.to - day.from) * 1000} height="112" viewBox={`${day.from * 1000} 0 ${Math.max(0, day.to - day.from) * 1000} 112`} preserveAspectRatio="none" overflow="hidden"
                        style:--day-color={quiet(day) ? 'var(--quiet)' : dayColor(day.number, theme)}>
                        <path d={own.area} class="day-fill" class:quiet={quiet(day)} />
                        <path d={own.line} class="day-line" />
                    </svg>
                {/each}
            {/if}
            {#each days.slice(0, -1) as day (day.number)}
                <line x1={endAt(day) * 1000} x2={endAt(day) * 1000} y1="0" y2="112" class:pinned={day.pinned} />
            {/each}
        </svg>
        {#each shownDays as { day } (day.number)}
            {@const stage = stageOf?.(day)}
            {#if stage}
                <div class="stage-span" style:left={`${share(day.from) * 100}%`} style:width={`${(share(day.to) - share(day.from)) * 100}%`}>
                    <span>Day {day.number}<br />Stage {stage}</span>
                </div>
            {/if}
        {/each}
        {#if hover !== null}
            {#if hoverHeight !== null}<i class="dot" style:left={`${share(hover) * 100}%`} style:top={`${top(hoverHeight) * 100}%`}></i>{/if}
            <div class="readout obc-float" bind:offsetWidth={readoutWidth} style:left={`${readoutLeft}px`}>
                <b>{distanceIn((hover - origin) * total * 1000).toFixed(Math.max(1, precision))} {settings.units}</b>
                {#if hoverHeight === null}<span>Elevation unknown</span>{:else}<b>{Math.round(heightIn(hoverHeight))} {heightUnit()}</b>{/if}
                {#if hoverGrade === null}<span>Grade unknown</span>
                {:else}
                    <!-- A grade that rounds to 0 has no direction. -->
                    {@const way = Math.round(hoverGrade) > 0 ? 'up' : Math.round(hoverGrade) < 0 ? 'down' : ''}
                    <span class="grade" aria-hidden="true"><i style:background={color(gradeBand(hoverGrade))}></i>{#if way}<Icon name={`triangle-${way}`} size={10} />{/if}<b>{formatPercent(Math.abs(hoverGrade))}</b></span>
                    <span class="visually-hidden">{formatPercent(Math.abs(hoverGrade))} {way}</span>
                {/if}
                {#if onPart && pointer !== null && !drag && !searched && !part && plotWidth > 420}
                    <span class="soft">↔ Drag to select</span>
                {/if}
                {#if hoverDay}<span class="soft">Day {hoverDay.number}</span>{/if}
                {#if hoverPushing && words.pushes}<span>Push bike</span>{:else if hoverPushing === null}<span>Access unverified</span>{/if}
            </div>
        {/if}
    </div>
    {/snippet}
    <div class="plot-rows" class:searchable={!!onPart} bind:this={rows}>
        <Lanes label="Profile" rows={[{ label: '', draw: profile, grow: true }]} {ticks} pointer={hover === null ? undefined : share(hover)}
            onpointer={point} part={seen && [share(seen[0]), share(seen[1])]} onpart={onPart && select} onclick={(_, row) => { if (row === null && zoom.canZoom) zoom.apply(); else if (seen) select(null); }}
            describedby={seen ? partId : undefined} />
    </div>
    <Surface {words} line={lineData} {total} from={shown.from} to={shown.to} bind:lit={surface} onHover={inspect} />
    {@render strip?.(shown.from, shown.to, inspect)}
    </div></div>
    {#if more}
        <button type="button" class="more-strips obc-key obc-small obc-square" aria-label="Show more profile details" aria-controls={bodyId}
            onclick={() => { if (body) body.scrollTop += body.clientHeight * .8; }}><Icon name="down" size={16} /></button>
    {/if}
    {/if}
</section>

<style>
    .more-strips { position: absolute; bottom: 4px; right: 12px; z-index: 2; }
    .elevation {
        position: relative;
        /* The grey of a quiet day on the map. */
        --quiet: color-mix(in srgb, var(--ink-faint) 55%, var(--panel));
        display: flex;
        flex-direction: column;
        /* At a short window, the map holds its minimum height and the body scrolls. */
        flex: 0 1 auto;
        min-height: 0;
        container-type: inline-size;
        padding: 12px 20px 10px;
        background: var(--panel);
    }
    .elevation.open { padding-bottom: 0; }
    .body {
        flex: 0 1 auto;
        min-height: 0;
        /* Into the side padding, so the scroll box does not cut a night disc at an end of the rail. */
        margin: 0 -20px;
        padding: 0 20px;
        overflow-y: auto;
        scrollbar-width: thin;
        scrollbar-color: var(--line-strong) transparent;
    }
    .content {
        position: relative;
        display: flex;
        flex-direction: column;
        min-height: 100%;
        padding-bottom: 10px;
    }
    .body.more::after {
        content: "";
        position: sticky;
        bottom: 0;
        display: block;
        height: 20px;
        margin-top: -20px;
        background: linear-gradient(color-mix(in srgb, var(--panel) 0%, transparent), var(--panel));
        pointer-events: none;
    }
    .title {
        display: flex;
        flex: none;
        flex-wrap: wrap;
        align-items: center;
        gap: 8px 16px;
        min-height: 42px;
        font-size: 14px;
    }
    .open .title { margin-bottom: 10px; }
    .fold { margin-left: auto; }
    .fold :global(svg) { transition: transform var(--open) var(--arrive); }
    .elevation:not(.open) .fold :global(svg) { transform: rotate(180deg); }
    @media (prefers-reduced-motion: reduce) { .fold :global(svg) { transition: none; } }
    .ramp-room {
        display: flex;
        flex: 1 1 0;
        justify-content: flex-end;
        min-width: 0;
        container-type: inline-size;
    }
    /* Down, the chips and Up. */
    .ramp-room.filled { min-width: 270px; }
    .ramp {
        display: inline-flex;
        align-items: center;
        gap: 8px;
        color: var(--ink-soft);
        font-size: 13px;
        white-space: nowrap;
    }
    .ramp :global(svg), .grade :global(svg) { flex: none; }
    .chips { display: flex; }
    .chips i { width: 13px; height: 12px; }
    .chips i:first-child { border-radius: 2px 0 0 2px; }
    .chips i:last-child { border-radius: 0 2px 2px 0; }
    .steps { color: var(--ink-faint); }
    /* The ramp with its steps is 421 px wide at 13 px. */
    @container (max-width: 421px) { .steps { display: none; } }
    .unavailable { margin: 4px 0 8px 62px; color: var(--ink-soft); font-size: 12px; }
    .rail {
        position: relative;
        flex: none;
        height: 26px;
        margin: 0 0 8px 62px;
    }
    .leg {
        position: absolute;
        top: 0;
        bottom: 0;
        box-sizing: border-box;
        display: flex;
        align-items: center;
        gap: 7px;
        min-width: 0;
        border-bottom: 3px solid var(--day-color);
        font-size: 13px;
        container-type: inline-size;
    }
    /* The disc of the night stands over the join of two days. */
    .leg.after-night { padding-left: 15px; }
    .leg.before-night { padding-right: 16px; }
    .leg b {
        display: grid;
        flex: none;
        place-items: center;
        width: 20px;
        height: 20px;
        border-radius: 50%;
        background: var(--day-color);
        /* White on the light colours, the dark panel on the dark ones (`dayColor`). */
        color: var(--panel);
        font: 700 12px var(--mono);
    }
    .leg span {
        min-width: 0;
        overflow: hidden;
        font-weight: 600;
        text-overflow: ellipsis;
        white-space: nowrap;
    }
    .leg span i { color: var(--ink-faint); font-style: normal; }
    .leg em {
        flex: none;
        margin-left: auto;
        color: var(--ink-soft);
        font: 12px var(--mono);
        font-style: normal;
    }
    /* Leave the night handles clear, even between very short days. */
    @container (max-width: 150px) { .leg span { display: none; } }
    @container (max-width: 100px) { .leg em { display: none; } }
    @container (width < 20px) { .leg b { display: none; } }
    .plot-rows.searchable { cursor: crosshair; }
    .plot-rows {
        display: flex;
        flex: 1;
        flex-direction: column;
        /* The strips scroll before the profile gets too flat to read: 72 px of plot over the ticks. */
        min-height: 94px;
        margin-left: 62px;
    }
    .plot {
        position: relative;
        height: 100%;
        border-bottom: 1.5px solid var(--ink);
    }
    .plot > svg {
        /* Out of the flow: the viewBox ratio would otherwise set the plot height. */
        position: absolute;
        top: 0;
        left: 0;
        width: 100%;
        height: 100%;
        overflow: hidden;
        /* The plot handles the pointer. A hit test on the long profile paths costs more than the rest of a hover step. */
        pointer-events: none;
    }
    .height {
        position: absolute;
        left: -62px;
        width: 54px;
        transform: translateY(-50%);
        color: var(--ink-faint);
        font: 12px var(--mono);
        text-align: right;
        white-space: nowrap;
    }
    .line, .day-line {
        fill: none;
        stroke-linejoin: round;
        vector-effect: non-scaling-stroke;
    }
    .line { stroke: var(--ink); stroke-width: 1.5; }
    .day-line { stroke: var(--day-color); stroke-width: 2; }
    .day-fill { fill: var(--day-color); fill-opacity: .2; }
    line {
        stroke: var(--ink);
        stroke-width: 1.5;
        stroke-dasharray: 4 4;
        vector-effect: non-scaling-stroke;
    }
    line.pinned { stroke-dasharray: none; }
    .handle {
        position: absolute;
        z-index: 1;
        top: 1px;
        box-sizing: border-box;
        display: grid;
        place-items: center;
        width: 20px;
        height: 20px;
        padding: 0;
        transform: translateX(-50%);
        border: 1.5px dashed var(--ink);
        border-radius: 50%;
        background: var(--panel);
        color: var(--ink);
        cursor: ew-resize;
        touch-action: none;
    }
    .handle.moved { border-style: dotted; }
    .handle:not(.pinned):is(:hover, :focus-visible, :active) {
        z-index: 2;
        border-style: solid;
        background: var(--amber);
        color: var(--on-amber);
        &::before, &::after {
            content: "";
            position: absolute;
            border-block: 4px solid transparent;
        }
        &::before { right: calc(100% + 4px); border-right: 5px solid var(--ink); }
        &::after { left: calc(100% + 4px); border-left: 5px solid var(--ink); }
    }
    .handle.pinned {
        border-style: solid;
        cursor: pointer;
    }
    .handle.active {
        outline: 2px solid var(--ink);
        outline-offset: 2px;
    }
    .handle:focus-visible {
        outline: 2px solid var(--ink);
        outline-offset: 3px;
    }
    .dot {
        position: absolute;
        z-index: 4;
        box-sizing: border-box;
        width: 9px;
        height: 9px;
        border: 2px solid var(--ink);
        border-radius: 50%;
        background: var(--panel);
        translate: -50% -50%;
        pointer-events: none;
    }
    /* Over the pointer layer of `Lanes`. */
    .readout {
        position: absolute;
        z-index: 4;
        top: 6px;
        box-sizing: border-box;
        display: flex;
        align-items: center;
        gap: 10px;
        height: 30px;
        padding: 0 10px;
        border-radius: var(--radius-control);
        font-size: 13px;
        white-space: nowrap;
        pointer-events: none;
    }
    .readout b { font: 700 14px var(--mono); }
    .readout .grade { display: inline-flex; align-items: center; gap: 5px; }
    .readout .grade i { width: 12px; height: 12px; border-radius: 2px; }
    .readout .soft { color: var(--ink-soft); }
    .stage-span { position: absolute; top: 4px; text-align: center; pointer-events: none; container-type: inline-size; }
    .stage-span span { display: none; color: var(--ink-soft); font-size: 11px; line-height: 1.2; }
    @container (min-width: 64px) { .stage-span span { display: inline; } }
</style>
