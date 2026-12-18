<script lang="ts" module>
    import type { PointKind } from '../../lib/planner/editor';

    export type CalloutKind = 'point' | 'stay' | 'place' | 'dayend' | 'add' | 'leg';
    export type EditableKind = Extract<PointKind, 'via' | 'pass' | 'waypoint' | 'night' | 'marker'>;
</script>

<script lang="ts">
    import { tick, type Snippet } from 'svelte';
    import Icon from '../../lib/ui/Icon.svelte';
    import { sleepCategories } from '../../lib/planner/poi-kinds';
    import Callout, { type Hint } from './Callout.svelte';
    import PlaceDetails from './PlaceDetails.svelte';
    import { radioKey } from '../../lib/ui/Segmented.svelte';
    import { dayColor } from '../../lib/planner/day-colors';
    import { canMoveLoopStart, hasEndpoints as endpointsChosen, multiDay, planView, provisionalDays, spotNights, type Day, type LegMode, type Place, type RoutePoint, type Trip } from '../../lib/planner/editor';
    import { nearestProgress, type Coordinate } from '../../lib/planner/geo';
    import type { RoutingLine } from '../../lib/planner/routing';
    import { distanceIn, heightIn, heightUnit } from '../../lib/settings/format';
    import { settings } from '../../lib/settings/settings.svelte';

    let {
        kind, trip, line, days, detailsError = '', night, point, place, coordinate, legMode, takeFocus = true,
        onClose, onEndpoint, onAddHere, onProbe, onLegMode, onInsert, onLoop, onLoopStart, onPick, onChooseNight, onStay, onAddVisit, onRename, onKind, onRemove, extra,
    }: {
        detailsError?: string;
        kind: CalloutKind;
        trip: Trip;
        /** The line of the trip, once it is calculated. */
        line?: RoutingLine;
        days: Day[];
        /** The day the rider works on. */
        night: number;
        point?: RoutePoint;
        /** The place of a place callout, or the mapped place a point was made from. */
        place?: Place;
        /** Where a place callout would pin the overnight. */
        coordinate?: Coordinate | null;
        legMode: LegMode;
        /** False keeps the focus where it is, such as in a radio group that moves on with the arrow keys. */
        takeFocus?: boolean;
        onEndpoint?: (kind: 'start' | 'finish') => void;
        onClose: () => void;
        onProbe?: (kind: EditableKind | null, night?: number) => void;
        onAddHere: (kind: EditableKind) => void;
        onLegMode: (mode: LegMode) => void;
        onInsert: () => void;
        /** "Back to start" on the finish. */
        onLoop?: () => void;
        /** "Start loop here" on the line of a loop. */
        onLoopStart?: () => void;
        onPick: () => void;
        /** Opens the towns to sleep in for the night of this day end. */
        onChooseNight: () => void;
        onStay: (ridingDay: number) => void;
        onAddVisit: (place: Place) => void;
        onRename: (label: string) => void;
        onKind: (kind: EditableKind) => void;
        onRemove: () => void;
        /** Extra details over the actions of an add callout, such as a data layer at this spot. */
        extra?: Snippet;
    } = $props();

    /** A tile of the bottom row. `name` is its name for a screen reader when its one word is too short. `note` is its line
     * of the hint, and its description for a screen reader. `go` is the usual action, in amber; the tip of the popup is
     * under the tile with `aim`. */
    type Tile = { id: string; label: string; name?: string; icon?: string; path?: string; note: string; key?: string; go?: boolean; aim?: boolean; danger?: boolean; disabled?: boolean; run: () => void };

    const uid = $props.id();
    /** The triangle of the start, as on its row of the list. */
    const START = 'M8 5v14l11-7z';
    const hasEndpoints = $derived(endpointsChosen(trip));
    const hasStart = $derived(trip.points.some(p => p.kind === 'start'));
    const multi = $derived(multiDay(trip));
    const legModes: { value: LegMode; label: string; icon: string; note: string }[] = [
        { value: 'routed', label: 'Roads', icon: 'route', note: 'The leg follows roads and paths.' },
        { value: 'straight', label: 'Straight', icon: 'straight', note: 'A straight line between its two points.' },
        { value: 'drawn', label: 'Freehand', icon: 'pencil', note: 'Draw the leg on the map.' },
    ];
    const pointIcons: Partial<Record<RoutePoint['kind'], string>> = { via: 'route', night: 'camp', marker: 'pin', pass: 'mountain' };

    let renaming = $state(false);
    let renameButton = $state<HTMLButtonElement>();

    // While the line of this trip is calculated, `days` are those of an earlier line: a spot waits for its own.
    const progress = $derived(coordinate && multi && line ? nearestProgress(planView(trip, line).coordinates, coordinate) : null);
    const sleepNights = $derived(progress === null ? [] : spotNights(days, progress));
    let stepped = $state<number>();
    /** The night the rider stepped to, else the day the rider works on when the spot can end it, else the nearer end of its day. */
    const sleepDay = $derived([stepped, night].find(n => n !== undefined && sleepNights.includes(n))
        ?? sleepNights.reduce((a, b) => Math.abs(days[b - 1].to - progress!) < Math.abs(days[a - 1].to - progress!) ? b : a, sleepNights[0]));
    const types = $derived(([
        { value: 'via', label: 'Shape', icon: 'route', note: 'The route passes here.' },
        { value: 'waypoint', label: 'Visit', icon: 'flag', note: 'A stop on the route.' },
        { value: 'night', label: 'Sleep', icon: 'camp', note: sleepDay ? `Day ${sleepDay} ends here.` : 'The end of a day.' },
        { value: 'marker', label: 'Marker', icon: 'pin', note: 'Leaves the route unchanged.' },
    ] as { value: EditableKind; label: string; icon: string; note: string }[]).filter(type => multi || type.value !== 'night'));
    const sleeps = $derived(hasEndpoints && sleepNights.length > 0);
    /** A spot picked for the night, or a place with beds or pitches: the night is its likely use, so the popup asks for its day only there. */
    const sleepFirst = $derived(!place || sleepCategories.some(category => category === place.category));
    const preview = $derived(sleeps ? provisionalDays(trip, line, sleepDay, progress!)[sleepDay - 1] : null);
    const removeTile: Tile = { id: 'remove', label: 'Remove', name: 'Remove point', icon: 'trash', note: 'Removes this point.', key: 'Delete', danger: true, run: () => onRemove() };
    const figures = (day: { distance: number; ascent: number }) => `${distanceIn(day.distance * 1000).toFixed(1)} ${settings.units} ↑ ${Math.round(heightIn(day.ascent))} ${heightUnit()}`;

    const startTile = (short: boolean): Tile => ({ id: 'start', label: short ? 'Start' : 'Start here', name: 'Start here', path: START, note: 'The route starts here.', run: () => onEndpoint?.('start') });
    const finishHint = $derived(trip.loop ? 'Open the loop and finish here.' : trip.points.some(p => p.kind === 'finish') ? 'The previous finish becomes a stop.' : 'The route ends here.');
    const finishTile = (short: boolean): Tile => ({ id: 'finish', label: short ? 'Finish' : 'Finish here', name: 'Finish here', icon: 'flag', note: finishHint, run: () => onEndpoint?.('finish') });
    const over = $derived(place?.category === 'peak' || place?.category === 'pass');
    /** The tiles of a place in their fixed order: Visit, Sleep, Start, Finish. Before the route has its two ends, only the ends. */
    const placeTiles = $derived.by((): Tile[] => {
        const ends = place && onEndpoint ? [startTile(true), finishTile(true)] : [];
        if (!hasEndpoints) return ends;
        return [
            ...place ? [{ id: 'visit', label: over ? 'Pass it' : 'Visit', name: over ? undefined : 'Add visit', icon: 'flag', note: 'A stop on the route.', run: () => onAddVisit(place) }] : [],
            ...sleeps ? [{ id: 'sleep', label: 'Sleep', name: 'Sleep here', icon: 'camp', note: `Day ${sleepDay} ends here.`, run: () => onStay(sleepDay) }] : [],
            ...ends,
        ];
    });
    /** The usual tile of a place: the missing end, the night at a place to sleep, else the visit. */
    const usual = $derived(!hasEndpoints ? (hasStart ? 'finish' : 'start') : sleeps && sleepFirst ? 'sleep' : place ? 'visit' : 'sleep');

    /** The amber tile of a row: its usual tile, moved along the row by the arrow keys. */
    const chosen = <T,>(tiles: T[], usual: number, shift: number) => tiles[((usual + shift) % tiles.length + tiles.length) % tiles.length];

    function rename(label: string) {
        if (!label.trim()) return;
        onRename(label.trim());
        renaming = false;
    }
</script>

{#snippet tile(t: Tile, action?: EditableKind)}
    <button type="button" class={['obc-key obc-tile', t.go && 'obc-amber go', t.danger && 'obc-danger']} aria-label={t.name ?? t.label} aria-describedby="{uid}-{t.id}" aria-keyshortcuts={t.key === 'Delete' ? 'Delete Backspace' : t.key}
        onpointerenter={() => action && onProbe?.(action, sleepDay)} onpointerleave={() => action && onProbe?.(null)}
        onfocus={() => action && onProbe?.(action, sleepDay)} onblur={() => action && onProbe?.(null)}
        data-hint={t.note} data-key={t.key} data-aim={t.aim ? '' : undefined} disabled={t.disabled} onclick={t.run}>
        <Icon name={t.icon} path={t.path} size={20} />{t.label}<span id="{uid}-{t.id}" hidden>{t.note}</span>
    </button>
{/snippet}
<!-- The line of the part under the pointer, or of the usual tile. A screen reader has it as the description of each tile. -->
{#snippet says(hint: Hint | null, usual: Hint)}
    {@const shown = hint ?? usual}
    <p class="hint" aria-hidden="true"><span>{shown.text}</span>{#if shown.key}<kbd class="obc-kbd">{shown.key}</kbd>{/if}</p>
{/snippet}
{#snippet title()}
    {#if point}
        <div class="title">
            {#if renaming}
                <!-- svelte-ignore a11y_autofocus -->
                <input class="rename" aria-label="Point name" value={point.label} autofocus
                    onchange={(event) => rename(event.currentTarget.value)}
                    onkeydown={(event) => {
                        if (event.key === 'Enter') rename(event.currentTarget.value);
                        if (event.key === 'Escape') {
                            // Removing a focused input may fire its change event; the old value keeps the cancelled name out.
                            event.currentTarget.value = point.label;
                            renaming = false;
                        }
                        if (!renaming) tick().then(() => renameButton?.focus());
                    }} />
            {:else}
                <h2>{point.kind === 'via' ? 'Shaping point' : point.label}</h2>
            {/if}
            {#if point.kind !== 'via'}
                <button type="button" class="icon" bind:this={renameButton} aria-label="Rename point" aria-expanded={renaming} data-hint="Change the name of this point." onclick={() => renaming = !renaming}><Icon name="pencil" size={14} /></button>
            {/if}
        </div>
    {/if}
{/snippet}
<Callout label="Map details" {onClose} {takeFocus}>
    {#snippet children(hint, shift)}
        {#if kind === 'add'}
            <header>
                <span class="glyph"><Icon name={hasEndpoints ? 'plus' : 'pin'} size={18} /></span>
                <div><h2>{hasEndpoints ? 'Add a point' : 'Plan from here'}</h2></div>
            </header>
            {@render extra?.()}
            <div class="dock">
                {#if hasEndpoints}
                    {@const go = chosen(types, 0, shift)}
                    {@render says(hint, { text: go.note, key: 'Enter' })}
                    <div class="tiles" style:--n={types.length}>
                        {#each types as type, i (type.value)}
                            {@render tile({ id: type.value, label: type.label, icon: type.icon, note: type.note, go: type === go, aim: i === 0, run: () => onAddHere(type.value) }, type.value)}
                        {/each}
                    </div>
                    {#if onEndpoint}
                        <div class="subs">
                            <button type="button" class="sub obc-key obc-small obc-quiet" data-hint="The start moves here." onclick={() => onEndpoint('start')}><Icon path={START} size={15} />Start here</button>
                            <button type="button" class="sub obc-key obc-small obc-quiet" data-hint={finishHint} onclick={() => onEndpoint('finish')}><Icon name="flag" size={15} />Finish here</button>
                        </div>
                    {/if}
                {:else if onEndpoint}
                    {@const ends = [startTile(false), finishTile(false)]}
                    {@const go = chosen(ends, hasStart ? 1 : 0, shift)}
                    {@render says(hint, { text: go.note, key: 'Enter' })}
                    <div class="tiles" style:--n={2}>
                        {#each ends as t, i (t.id)}{@render tile({ ...t, go: t === go, aim: i === (hasStart ? 1 : 0) })}{/each}
                    </div>
                {/if}
            </div>
        {:else if kind === 'leg'}
            <header>
                <span class="glyph on-route"><Icon name="route" size={16} /></span>
                <div><h2>This leg</h2></div>
            </header>
            <div class="track obc-join" role="radiogroup" aria-label="Leg mode" style:--n={3}>
                {#each legModes as mode, i (mode.value)}
                    <button type="button" class="obc-key obc-tile" role="radio" aria-checked={legMode === mode.value} tabindex={legMode === mode.value ? 0 : -1} data-hint={mode.note}
                        onclick={() => onLegMode(mode.value)} onkeydown={(event) => radioKey(event, i, legModes.length, next => onLegMode(legModes[next].value))}>
                        <Icon name={mode.icon} size={20} />{mode.label}
                    </button>
                {/each}
            </div>
            {@const legTiles = [
                { id: 'insert', label: 'Add point here', icon: 'plus', note: 'A new point on this leg.', run: onInsert },
                ...canMoveLoopStart(trip) ? [{ id: 'loop', label: 'Start loop here', icon: 'loop', note: 'The start moves here. The stops keep their order.', run: () => onLoopStart?.() }] : [],
            ]}
            {@const go = chosen(legTiles, 0, shift)}
            <div class="dock">
                {@render says(hint, { text: go.note, key: 'Enter' })}
                <div class="tiles" style:--n={legTiles.length}>
                    {#each legTiles as t, i (t.id)}{@render tile({ ...t, go: t === go, aim: i === 0 })}{/each}
                </div>
            </div>
        {:else if kind === 'dayend'}
            {@const day = days[night - 1]}
            <header>
                <span class="glyph day" style:--day={dayColor(night)}>{night}</span>
                <div><h2>Day {night} ends here</h2><p class="meta">For now{day ? ` · ${figures(day)}` : ''}</p></div>
            </header>
            {@const nightTiles = [
                { id: 'town', label: 'Choose a town', icon: 'camp', note: 'Towns with a place to sleep near here.', run: onChooseNight },
                { id: 'pick', label: 'Pick on the map', icon: 'map', note: 'Click the spot of the night on the map.', run: onPick },
            ]}
            {@const go = chosen(nightTiles, 0, shift)}
            <div class="dock">
                {@render says(hint, { text: go.note, key: 'Enter' })}
                <div class="tiles" style:--n={2}>
                    {#each nightTiles as t, i (t.id)}{@render tile({ ...t, go: t === go, aim: i === 0 })}{/each}
                </div>
            </div>
        {:else if kind === 'stay' && place}
            <PlaceDetails {place} error={detailsError} />
        {:else if kind === 'place'}
            {#if place}
                <PlaceDetails {place} error={detailsError} />
            {:else}
                <header>
                    <span class="glyph"><Icon name="camp" size={18} /></span>
                    <div><h2>Overnight spot</h2></div>
                </header>
            {/if}
            {#if sleeps && sleepFirst}
                {@const pinned = days[sleepDay - 1]?.pinned}
                <div class="night">
                    <span class="stepper obc-join">
                        <button type="button" class="obc-key obc-small" aria-label="Earlier day" disabled={sleepDay <= sleepNights[0]} onclick={() => stepped = sleepDay - 1}><Icon name="chevron" size={14} /></button>
                        <span class="obc-key obc-small obc-value">Day {sleepDay}</span>
                        <button type="button" class="obc-key obc-small" aria-label="Later day" disabled={sleepDay >= sleepNights[sleepNights.length - 1]} onclick={() => stepped = sleepDay + 1}><Icon name="chevron" size={14} /></button>
                    </span>
                    <span class="meta" role="status">
                        {#if pinned}replaces {pinned.label}{/if}{#if preview}{pinned ? ' · ' : 'would be '}<b>{figures(preview)}</b>{/if}
                    </span>
                </div>
            {/if}
            {#if placeTiles.length}
                {@const first = Math.max(0, placeTiles.findIndex(t => t.id === usual))}
                {@const go = chosen(placeTiles, first, shift)}
                <div class="dock">
                    {@render says(hint, { text: go.note, key: 'Enter' })}
                    <div class="tiles" style:--n={placeTiles.length}>
                        {#each placeTiles as t, i (t.id)}{@render tile({ ...t, go: t === go, aim: i === first })}{/each}
                    </div>
                </div>
            {/if}
        {:else if kind === 'point' && point}
            {@const typed = hasEndpoints && point.kind !== 'start' && point.kind !== 'finish'}
            {#if place}
                <PlaceDetails {place} {title} error={detailsError} />
            {:else}
                <header>
                    <span class="glyph"><Icon name={pointIcons[point.kind] ?? 'flag'} path={point.kind === 'start' ? START : undefined} size={18} /></span>
                    <div>{@render title()}</div>
                </header>
            {/if}
            {#if point.kind === 'finish' && hasEndpoints}
                <div class="subs" style:--n={1}>
                    <button type="button" class="sub obc-key obc-small obc-quiet" data-hint="The route returns to the start, and this point is the last stop." onclick={onLoop}><Icon name="loop" size={15} />Back to start</button>
                </div>
            {/if}
            <div class="dock">
                {#if typed}
                    {@render says(hint, { text: types.find(type => type.value === point.kind)?.note ?? '' })}
                    <div class="split">
                        <div class="track obc-join" role="radiogroup" aria-label="Point type" style:--n={types.length}>
                            {#each types as type, i (type.value)}
                                <button type="button" class="obc-key obc-tile" role="radio" aria-checked={point.kind === type.value} tabindex={point.kind === type.value || (i === 0 && !types.some(t => t.value === point.kind)) ? 0 : -1}
                                    data-hint={type.note} data-aim={point.kind === type.value ? '' : undefined} data-asks={type.value === 'night' ? '' : undefined}
                                    onclick={() => onKind(type.value)} onkeydown={(event) => radioKey(event, i, types.length, next => onKind(types[next].value))}>
                                    <Icon name={type.icon} size={20} />{type.label}
                                </button>
                            {/each}
                        </div>
                        {@render tile(removeTile)}
                    </div>
                {:else}
                    <!-- The one action of an end lies straight over its pin, where the pointer that opened the popup is. -->
                    {@render says(hint, { text: 'Drag the pin to move this point.' })}
                    <div class="tiles" style:--n={1}>{@render tile({ ...removeTile, aim: true })}</div>
                {/if}
            </div>
        {/if}
    {/snippet}
</Callout>

<style>
    .title {
        display: flex;
        align-items: center;
        gap: 4px;
        min-height: 20px;
    }
    .icon {
        flex: none;
        display: grid;
        place-items: center;
        width: 24px;
        height: 24px;
        margin-block: -2px;
        padding: 0;
        border-radius: 4px;
        color: var(--ink-soft);
    }
    .icon:hover {
        background: var(--tan-1);
        color: var(--ink);
    }
    /* The field takes the place of the title, with its text where the title was. */
    .rename {
        flex: 1;
        min-width: 0;
        height: 26px;
        margin: -4px 0 -4px -7px;
        padding: 0 6px;
        border: 1px solid var(--line-strong);
        border-radius: var(--radius-control);
        background: var(--panel);
        color: var(--ink);
        font: 700 15px var(--sans);
    }
    /* The day of the night: one click on an arrow for each day, and what the day would be. */
    .night {
        display: flex;
        align-items: center;
        gap: 10px;
    }
    .night b {
        color: var(--ink);
        font-weight: 700;
    }
    .stepper {
        flex: none;
        font-variant-numeric: tabular-nums;
    }
    .stepper button {
        width: 32px;
        padding: 0;
    }
    .stepper button:first-child :global(svg) {
        transform: scaleX(-1);
    }
</style>
