<script lang="ts">
    import Icon from '../../lib/ui/Icon.svelte';

    /** A value between a minus and a plus key, small enough to stand in a sentence. A key with no step is off. */
    let { label, text, width, less, more }: { label: string; text: string; width: string; less?: () => void; more?: () => void } = $props();
</script>

<span class="obc-join" role="group" aria-label={label}>
    <button type="button" class="obc-key obc-small obc-square" aria-label={`${label}: less`} disabled={!less} onclick={less}><Icon name="minus" size={14} /></button>
    <output class="obc-key obc-small obc-value" style:width>{text}</output>
    <button type="button" class="obc-key obc-small obc-square" aria-label={`${label}: more`} disabled={!more} onclick={more}><Icon name="plus" size={14} /></button>
</span>

<style>
    /* Tripled to outrank the small square key. */
    .obc-square.obc-square.obc-square {
        width: 28px;
    }
    output {
        padding: 0;
        font-size: 15px;
        font-variant-numeric: tabular-nums;
    }
</style>
