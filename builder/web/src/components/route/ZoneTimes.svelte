<script lang="ts">
    import { duration } from '../../lib/planner/editor';
    import type { Channel } from '../../lib/ride/numbers';
    import { ROUTES } from '../../lib/routes';

    /** The time in each zone of a sensor of a ride: one row for each zone, the easiest first, with the colour and the name
     * of the zone, a bar of its time against the longest, and the time. The times are in hours and minutes; where the
     * longest is under SHORT_S, as in a short stretch of a ride, they are in minutes and seconds. A sensor with no limit
     * shows the link to the Settings. */
    let { channel, unit, missing }: {
        channel: Channel;
        /** The unit of the zones: "bpm" or "W". */
        unit: string;
        /** The limit that the zones need, such as "maximum heart rate". */
        missing: string;
    } = $props();

    const SHORT_S = 600;
    const longest = $derived(Math.max(1, ...(channel.zones ?? []).map(zone => zone.seconds)));
    const time = $derived(longest < SHORT_S
        ? (seconds: number) => `${Math.floor(Math.round(seconds) / 60)}m ${Math.round(seconds) % 60}s`
        : (seconds: number) => duration(seconds / 3600));
    const zones = $derived((channel.zones ?? []).map(({ zone, seconds }, i) => ({
        name: zone.name, seconds, colour: `var(--zone-${i + 1})`,
        text: `${zone.name} · ${Number.isFinite(zone.to) ? `${zone.from}–${zone.to}` : `${zone.from}+`} ${unit} · ${time(seconds)}`,
    })));
</script>

{#if !channel.zones}
    <p class="note">Set your {missing} in <a href={ROUTES.settings}>Settings</a> to see zones.</p>
{:else}
    <ul class="zones">
        {#each zones as zone (zone.name)}
            <li title={zone.text}>
                <i style:background={zone.colour}></i><span>{zone.name}</span>
                <span class="track" role="img" aria-label={zone.text}><span style:width={`${zone.seconds / longest * 100}%`} style:background={zone.colour}></span></span>
                <b>{time(zone.seconds)}</b>
            </li>
        {/each}
    </ul>
{/if}

<style>
    .note {
        margin: 0;
        color: var(--ink-soft);
        font-size: 13px;
    }
    .note a {
        color: inherit;
    }
    ul {
        margin: 0;
        padding: 0;
        list-style: none;
    }
    li {
        display: grid;
        grid-template-columns: 10px 22px minmax(0, 1fr) 56px;
        gap: 8px;
        align-items: center;
        height: 30px;
        font-size: 14px;
    }
    i {
        width: 10px;
        height: 10px;
        border-radius: 2px;
    }
    li > span:first-of-type {
        font-family: var(--mono);
    }
    /* The bar starts at the left edge of its track. */
    .track {
        height: 12px;
        overflow: hidden;
        border-radius: 2px;
        background: var(--tan-1);
    }
    .track span {
        display: block;
        height: 100%;
    }
    b {
        font: 700 14px var(--mono);
        font-variant-numeric: tabular-nums;
        text-align: right;
    }
</style>
