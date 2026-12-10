<!-- The number of days, and the only control that sets the type: 1 day is a route, 2 or more a multi-day trip. -->
<script lang="ts">
    import { tick } from 'svelte';
    import Icon from '../../lib/ui/Icon.svelte';
    import { fewerDays, maxRidingDays, multiDay, routeToTrip, setDays, type Trip } from '../../lib/planner/editor';
    import type { RoutingLine } from '../../lib/planner/routing';

    let { trip, line, onChange, onLimit }: {
        trip: Trip; line: RoutingLine | undefined;
        onChange: (next: Trip) => void;
        /** A press of + at the most days. */
        onLimit: () => void;
    } = $props();

    const days = $derived(multiDay(trip) ? trip.days : 1);
    const text = (days: number) => `${days} ${days === 1 ? 'day' : 'days'}`;
    let fewerButton: HTMLButtonElement, moreButton: HTMLButtonElement;

    // A focused button that becomes disabled drops the focus to the body.
    async function keepFocus(pressed: HTMLButtonElement, other: HTMLButtonElement) {
        const focused = document.activeElement === pressed;
        await tick();
        if (focused && pressed.disabled) other.focus();
    }

    function more() {
        if (days >= maxRidingDays) return onLimit();
        onChange(days > 1 ? setDays(trip, days + 1) : routeToTrip(trip, line));
    }

    function fewer() {
        void keepFocus(fewerButton, moreButton);
        onChange(fewerDays(trip));
    }
</script>

<div class="days obc-join" role="group" aria-label="Number of days">
    <button type="button" class="obc-key obc-square" aria-label="One day fewer" bind:this={fewerButton} disabled={days === 1} onclick={fewer}><Icon name="minus" /></button>
    <span class="count obc-key obc-value"><span class:guess={days > 1 && !trip.daysSet}>{text(days)}</span></span>
    <!-- At the most days the + stays in the focus order, so a press can say why it adds no day. -->
    <button type="button" class="obc-key obc-square" aria-label="One day more" bind:this={moreButton} aria-disabled={days >= maxRidingDays} onclick={more}><Icon name="plus" /></button>
</div>

<style>
    /* Joined keys of the trip row (`TripRow`), which take the free width of the line. */
    .days {
        flex: 1;
        min-width: 140px;
    }
    .count {
        flex: 1;
        min-width: 0;
        font-variant-numeric: tabular-nums;
    }
    /* A guessed count: the planner set it, the rider did not. */
    .count .guess {
        color: var(--ink-soft);
        text-decoration: underline dotted 1.5px;
        text-underline-offset: 4px;
    }
</style>
