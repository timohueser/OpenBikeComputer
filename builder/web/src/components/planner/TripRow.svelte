<!-- The trip row: the shape of the route, the day count and the dates, as keys in one line. The day cards show the
     dates, so the row shows none. -->
<script lang="ts">
    import DayCount from './DayCount.svelte';
    import Icon from '../../lib/ui/Icon.svelte';
    import { radioKey } from '../../lib/ui/Segmented.svelte';
    import { drop } from '../../lib/ui/motion';
    import { isThereAndBack, multiDay, oneWay, thereAndBack, type Trip } from '../../lib/planner/editor';
    import { addDays, weekdayLabel } from '../../lib/planner/layers/data-layer';
    import type { RoutingLine } from '../../lib/planner/routing';

    let { trip, line, onChange, onShape, onDays, onLimit }: {
        trip: Trip; line: RoutingLine | undefined;
        onChange: (next: Trip) => void;
        /** A change of the shape, which adds or removes route points. */
        onShape: (next: Trip) => void;
        /** A change of the day count, which can change the type of the route. */
        onDays: (next: Trip) => void;
        /** A press of + at the most days. */
        onLimit: () => void;
    } = $props();

    let dating = $state(false);
    let root = $state<HTMLDivElement>();
    const back = $derived(isThereAndBack(trip));
    const loop = $derived(!!trip.loop && !back);
    // The first shape is the route as planned, and its word names what the route is: a loop is no third choice.
    const shapes = $derived([
        { icon: { name: loop ? 'loop' : 'arrow' }, label: loop ? 'Loop' : 'One way', chosen: !back,
            choose: () => onShape(oneWay(trip)) },
        { icon: { path: 'M4 8h14m-4-4 4 4-4 4M20 16H6m4-4-4 4 4 4' }, label: 'There and back', chosen: back,
            choose: () => onShape(thereAndBack(trip)) },
    ]);
    const last = $derived(trip.startDate && addDays(trip.startDate, multiDay(trip) ? trip.days - 1 : 0));
    const range = $derived(!trip.startDate || !last ? 'Any date' : last === trip.startDate ? weekdayLabel(last, true)
        : `${weekdayLabel(trip.startDate, trip.startDate.slice(0, 7) !== last.slice(0, 7))} – ${weekdayLabel(last, true)}`);

    function choose(index: number) {
        if (!shapes[index].chosen) shapes[index].choose();
    }

    function close() {
        dating = false;
        root?.querySelector<HTMLElement>('.date')?.focus();
    }
</script>

<svelte:window onpointerdown={(event) => { if (dating && !root?.contains(event.target as Node)) dating = false; }} />

<div class="trip-row">
    <div class="obc-join" role="radiogroup" aria-label="Route shape">
        {#each shapes as { icon, label, chosen }, index (index)}
            <button type="button" class={['obc-key', { 'obc-square': !chosen }]} role="radio" aria-checked={chosen} aria-label={chosen ? undefined : label} title={chosen ? undefined : label}
                tabindex={chosen ? 0 : -1} onclick={() => choose(index)} onkeydown={(event) => radioKey(event, index, shapes.length, choose)}>
                <Icon {...icon} />{#if chosen}{label}{/if}
            </button>
        {/each}
    </div>
    <DayCount {trip} {line} onChange={onDays} {onLimit} />
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="dates" bind:this={root} onkeydown={(event) => { if (event.key === 'Escape' && dating) { event.stopPropagation(); close(); } }}>
        <button type="button" class="date obc-key obc-square" aria-label={`Trip dates: ${range}`} title={`Trip dates: ${range}`} aria-expanded={dating} onclick={() => dating = !dating}>
            <Icon name="calendar" />
        </button>
        {#if dating}
            <div class="popover obc-float" in:drop>
                <label>First day
                    <input class="obc-field" type="date" value={trip.startDate ?? ''} onchange={(event) => {
                        const date = event.currentTarget.value;
                        onChange({ ...trip, startDate: date || undefined });
                    }} />
                </label>
                <div class="popover-buttons">
                    {#if trip.startDate}<button type="button" class="obc-key obc-small obc-quiet obc-danger" onclick={() => { onChange({ ...trip, startDate: undefined }); close(); }}>Clear dates</button>{/if}
                    <button type="button" class="done obc-key obc-small obc-amber" onclick={close}>Done</button>
                </div>
            </div>
        {/if}
    </div>
</div>

<style>
    /* The keys wrap in a narrow side panel. */
    .trip-row {
        position: relative;
        display: flex;
        flex-wrap: wrap;
        gap: 8px;
    }
    .popover {
        position: absolute;
        z-index: 40;
        /* Under the start of the row, not of the date key: the key is the last one, and a phone is narrow. */
        top: 100%;
        left: 0;
        width: min(280px, 100%);
        box-sizing: border-box;
        margin-top: 6px;
        padding: 12px;
    }
    label {
        display: flex;
        flex-direction: column;
        gap: 5px;
        font-size: 13px;
        color: var(--ink-soft);
    }
    input {
        width: 100%;
        color: var(--ink);
        font-weight: 600;
    }
    /* The field draws its focus. */
    input:focus-visible { outline: none; }
    .popover-buttons {
        display: flex;
        align-items: center;
        gap: 8px;
        margin-top: 12px;
    }
    .done { margin-left: auto; }
</style>
