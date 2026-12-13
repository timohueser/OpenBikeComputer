<script lang="ts">
    import type { Snippet } from 'svelte';
    import { drop } from '../../lib/ui/motion';

    /** A map key that opens a panel to its left: `label` names the key and the panel. The key stays down while the
     * panel is open. */
    let { label, button, children }: { label: string; button: Snippet; children: Snippet } = $props();

    let open = $state(false);
    // The top of the key in the column, where the panel grows from.
    let origin = $state(0);
    let root: HTMLDivElement;
    let opener: HTMLButtonElement;

    function outside(event: PointerEvent) {
        if (open && !root.contains(event.target as Node)) open = false;
    }

    // A focus that moves to another control closes the panel, so only one panel of the controls is open.
    function leave(event: FocusEvent) {
        if (open && event.relatedTarget && !root.contains(event.relatedTarget as Node)) open = false;
    }

    function key(event: KeyboardEvent) {
        if (event.key !== 'Escape' || !open) return;
        event.stopPropagation();
        open = false;
        opener.focus();
    }
</script>

<svelte:window onpointerdown={outside} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="control" bind:this={root} onkeydown={key} onfocusout={leave}>
    <button type="button" class="obc-key obc-square" bind:this={opener} aria-label={label} aria-expanded={open} aria-haspopup="dialog" onclick={event => { origin = event.currentTarget.offsetTop; open = !open; }}>{@render button()}</button>
    {#if open}
        <!-- The panel takes the focus, so Escape reaches it also where a click does not focus the button (Safari). It
             grows from the corner of its key. -->
        <div class="panel obc-float" role="dialog" aria-label={label} tabindex="-1" style:transform-origin={`calc(100% + 12px) ${origin}px`}
            {@attach panel => panel.focus({ preventScroll: true })} out:drop={{ leave: true }}>{@render children()}</div>
    {/if}
</div>

<style>
    /* Positioned against the column of keys, as the drawing has it: level with the first key, 12 px beside the column,
       inside the map. */
    .panel {
        position: absolute;
        top: 0;
        right: 50px;
        max-width: calc(100vw - 74px);
        max-height: calc(var(--map-height, 100vh) - 24px);
        box-sizing: border-box;
        overflow: auto;
        outline: none;
        transition: opacity var(--open) var(--arrive), transform var(--open) var(--arrive);
    }
    @starting-style {
        .panel {
            opacity: 0;
            transform: translateY(-4px) scale(.96);
        }
    }
    @media (prefers-reduced-motion: reduce) {
        .panel {
            transition-property: opacity;
            transition-duration: var(--tint);
        }
    }
</style>
