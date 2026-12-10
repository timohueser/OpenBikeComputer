<script lang="ts">
    import type { HoursStatus } from '../../lib/planner/search/types';
    let { value }: { value: HoursStatus } = $props();
    const labels = { open: 'Open', closed: 'Closed', unknown: 'Hours unknown' };
</script>
<span class="status-line">
    <span class="badge obc-tag" data-state={value.state}>{labels[value.state]}</span>
    {#if value.closesAt}<span>Closes at {value.closesAt}</span>{/if}
</span>
<style>
    .status-line { display: flex; align-items: center; flex-wrap: wrap; gap: 6px; margin-top: 4px; color: var(--ink-soft); font: 400 12px/1.4 var(--sans); font-variant-numeric: tabular-nums; }
    .badge[data-state="open"] { color: var(--water); }
    .badge[data-state="closed"] { color: var(--coral); }
</style>
