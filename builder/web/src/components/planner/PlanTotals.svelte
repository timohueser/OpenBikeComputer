<script lang="ts">
    import { distanceIn, heightIn, heightUnit } from '../../lib/settings/format';
    import { settings } from '../../lib/settings/settings.svelte';

    /** The totals of the whole plan as four figures, each a number over its name. */
    let { distance, ascent, descent, hours, walking = false }: { distance: number; ascent: number | null; descent: number | null; walking?: boolean; hours: number | null } = $props();
    const minutes = $derived(hours === null ? null : Math.round(hours * 60));
</script>

{#snippet triangle(up: boolean)}
    <svg viewBox="0 0 24 24" aria-hidden="true"><path d={up ? 'M12 5 20 19H4Z' : 'M12 19 4 5h16Z'} /></svg>
{/snippet}

<!-- An unknown figure is a dash, without a unit. -->
<div class="plan-totals obc-figs" role="group" aria-label="Whole plan">
    <div class="obc-fig"><b>{distanceIn(distance * 1000).toFixed(1)}<small>{settings.units}</small></b><span>Distance</span></div>
    <div class="obc-fig"><b>{@render triangle(true)}{#if ascent === null}—{:else}{Math.round(heightIn(ascent))}<small>{heightUnit()}</small>{/if}</b><span>Climb</span></div>
    <div class="obc-fig"><b>{@render triangle(false)}{#if descent === null}—{:else}{Math.round(heightIn(descent))}<small>{heightUnit()}</small>{/if}</b><span>Descent</span></div>
    <div class="obc-fig"><b>{#if minutes === null}—{:else}{Math.floor(minutes / 60)}:{String(minutes % 60).padStart(2, '0')}<small>h</small>{/if}</b><span>{walking ? 'Walk time' : 'Ride time'}</span></div>
</div>

<style>
    svg { fill: currentColor; }
    /* On a phone the four figures and the key of the drawer share one row. */
    @container (max-width: 520px) {
        .plan-totals > .obc-fig { padding: 0 10px; }
        .plan-totals > .obc-fig:first-child { padding-left: 0; }
        .obc-fig > b { font-size: 16px; }
    }
</style>
