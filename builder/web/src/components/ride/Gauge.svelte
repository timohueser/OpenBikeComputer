<script lang="ts">
    import { zoneOf, type Zone } from '../../lib/settings/zones';

    /** The five zones as one bar, with a needle at the value. The zone of the value has its colour; the zone to ride in has an outline. */
    let { zones, value, target }: { zones: Zone[]; value: number; target?: number } = $props();
    const zone = $derived(zoneOf(zones, value));
    /** Each zone has the same width; the last one, which has no end, ends at 1.4 times its start. */
    const at = $derived.by(() => {
        const { from, to } = zones[zone], end = Number.isFinite(to) ? to + 1 : from * 1.4;
        return (zone + Math.min(1, (value - from) / (end - from))) / zones.length * 100;
    });
</script>

<div class="gauge" aria-hidden="true">
    {#each zones as { name }, i (name)}<i class:on={value > 0 && i === zone} class:target={i === target} style:--zone={`var(--zone-${i + 1})`}></i>{/each}
    <b style:left={`${at}%`}></b>
</div>

<style>
    .gauge {
        position: relative;
        display: flex;
        gap: 2px;
        height: 9px;
        margin-top: 9px;
    }
    i {
        flex: 1;
        background: var(--tan-2);
    }
    i:first-child {
        border-radius: 2px 0 0 2px;
    }
    i:nth-child(5) {
        border-radius: 0 2px 2px 0;
    }
    .on {
        background: var(--zone);
    }
    .target {
        z-index: 1;
        outline: 2px solid var(--ink);
        outline-offset: 1px;
        border-radius: 1px;
    }
    b {
        z-index: 2;
        position: absolute;
        top: -8px;
        margin-left: -6px;
        border: 6px solid transparent;
        border-top: 9px solid var(--ink);
        border-bottom: 0;
    }
</style>
