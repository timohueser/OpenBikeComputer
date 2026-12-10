<script lang="ts">
    import Icon from '../../lib/ui/Icon.svelte';
    import { clock } from '../../lib/planner/editor';
    import { distanceIn, heightIn, heightUnit } from '../../lib/settings/format';
    import { settings } from '../../lib/settings/settings.svelte';

    /** The totals of the whole plan as four figures, each a number over its name. */
    let { distance, ascent, descent, hours, walking = false }: { distance: number; ascent: number | null; descent: number | null; walking?: boolean; hours: number | null } = $props();
    const minutes = $derived(hours === null ? null : Math.round(hours * 60));
    const km = $derived(distanceIn(distance * 1000).toFixed(1));
    const up = $derived(ascent === null ? null : Math.round(heightIn(ascent)));
    const down = $derived(descent === null ? null : Math.round(heightIn(descent)));
    /** The time as a screen reader says it well, "4 h 53 m": the figure is a clock, "4:53 h". */
    const spoken = (minutes: number) => minutes < 60 ? `${minutes} min` : `${Math.floor(minutes / 60)} h ${minutes % 60} m`;
</script>

<!-- A figure is drawn for the eye and written out for a screen reader. An unknown figure is a dash, without a unit. -->
{#snippet figure(label: string, value: number | string | null, unit: string, icon?: string, said = `${value} ${unit}`)}
    <div class="obc-fig">
        <b aria-hidden="true">{#if icon}<Icon name={icon} />{/if}{#if value === null}—{:else}{value}<small>{unit}</small>{/if}</b>
        <span>{label}</span><span class="spoken">{value === null ? 'unknown' : said}</span>
    </div>
{/snippet}

<div class="plan-totals obc-figs" role="group" aria-label="Whole plan">
    {@render figure('Distance', km, settings.units)}
    {@render figure('Ascent', up, heightUnit(), 'triangle-up')}
    {@render figure('Descent', down, heightUnit(), 'triangle-down')}
    {@render figure(walking ? 'Walking time' : 'Riding time', hours === null ? null : clock(hours), 'h', undefined, minutes === null ? '' : spoken(minutes))}
</div>

<style>
    .spoken { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
    /* No divider follows the last figure, so it needs no room on its right. */
    .plan-totals > .obc-fig:last-child { padding-right: 0; }
    /* On a phone the four figures and the key of the drawer share one row. */
    @container (max-width: 520px) {
        .plan-totals > .obc-fig { padding: 0 10px; }
        .plan-totals > .obc-fig:first-child { padding-left: 0; }
        .obc-fig > b { font-size: 16px; }
    }
</style>
