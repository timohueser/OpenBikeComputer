<script lang="ts" module>
    import type { Legend } from '../../lib/planner/layers/data-layer';

    /**
     * The legend of a layer that is on. `note` ends the name, and `hint` explains it on hover. `zoomIn` dims the swatches
     * of a layer that the map does not draw at its zoom. A layer with no legend yet shows `text`, such as an error.
     */
    export interface MapLegend { label: string; legend?: Legend; text?: string; note?: string; hint?: string; zoomIn?: () => void }
</script>

<script lang="ts">
    import LayerLegend from './LayerLegend.svelte';

    /** One frame for each legend, from the top. */
    let { legends, room, reserve }: { legends: MapLegend[]; room: number; reserve: number } = $props();
    let height = $state(0);
    let open = $state(false);
    let button = $state<HTMLButtonElement>();
    let root: HTMLDivElement;
    const folded = $derived(height + reserve > room);

    function escape(event: KeyboardEvent) {
        if (event.key !== 'Escape' || !open) return;
        event.stopPropagation();
        open = false;
        button?.focus();
    }
</script>

<svelte:window onpointerdown={event => { if (!root.contains(event.target as Node)) open = false; }} />

<!-- Keep measuring the full stack when folded. Opening the key must not move the map. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="legends" class:folded bind:this={root} onkeydown={escape} onfocusout={event => { if (!root.contains(event.relatedTarget as Node)) open = false; }}>
    {#if folded}
        <button type="button" class="obc-key obc-small" bind:this={button} aria-expanded={open} onclick={() => open = !open}>Map legend</button>
    {/if}
    <div class="list" class:closed={folded && !open} style:--room={`${room}px`}>
        <div class="stack" bind:clientHeight={height}>
            {#each legends as { label, legend, text, note, hint, zoomIn } (label)}
                <div class="frame" class:faint={!!zoomIn} role="status">
                    <span class="name"><strong>{label}</strong>{#if zoomIn}{' · '}<button type="button" aria-label={`Zoom in to show ${label}`} onclick={() => {
                        if (folded) { open = false; button?.focus(); }
                        zoomIn();
                    }}>zoom in</button>{:else if note}<span title={hint}>{` · ${note}`}</span>{/if}</span>
                    {#if legend}<LayerLegend {legend} label={`${label} colours`} />{:else}{text}{/if}
                </div>
            {/each}
        </div>
    </div>
</div>

<style>
    .legends { position: relative; pointer-events: none; }
    button, .frame { pointer-events: auto; }
    .stack { display: grid; gap: 8px; }
    .folded .list {
        position: absolute;
        bottom: calc(100% + 8px);
        width: 100%;
        /* Leave the key, the gap and the map margin clear. */
        max-height: calc(var(--room) - 52px);
        overflow: auto;
        overscroll-behavior: contain;
        pointer-events: auto;
    }
    .closed { visibility: hidden; }
    /* A note never changes the height of a frame: the map fits a route clear of the frames, so a height that follows the
       zoom would move the zoom again. The name has a line of its own, and the swatches wrap under it. */
    .frame { justify-self: start; box-sizing: border-box; max-width: 100%; min-height: 32px; display: flex; flex-direction: column; align-items: flex-start; gap: 4px 14px; padding: 6px 12px; border: 1px solid var(--line); border-radius: var(--radius-frame); background: var(--panel); font-size: 13px; color: var(--ink-soft); }
    .name { max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    .name button { background: none; border: 0; padding: 0 2px; font: inherit; color: var(--ink); text-decoration: underline; text-underline-offset: 3px; cursor: pointer; }
    /* From this width of the stack of legends, each frame is one line that never wraps. The longest frame with its longest
       note, the steepness with "coarse terrain here", fits with some room for another font. */
    @container (min-width: 760px) {
        .frame { flex-direction: row; align-items: center; padding-block: 0; white-space: nowrap; }
        .frame > :global(*) { flex: none; }
    }
    strong { font-weight: 700; color: var(--ink); }
    .faint :global(.swatch), .faint :global(.bar) { opacity: 0.4; }
    [title] { cursor: help; }
</style>
