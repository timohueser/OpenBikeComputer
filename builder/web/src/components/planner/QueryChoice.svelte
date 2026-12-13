<!-- One choice of a slot of the planner search, a row of a menu with a check when it is chosen, and what belongs to the
     choice under it once it is chosen, such as the kinds under a kind. The panel decides what a press on the chosen row
     does. -->
<script lang="ts">
    import type { Snippet } from 'svelte';
    import Icon from '../../lib/ui/Icon.svelte';
    import { unfold } from '../../lib/ui/motion';

    let { label, icon, path, on, onclick, children }: {
        label: string; icon?: string;
        /** A 24 px stroke path in place of the named icon. */
        path?: string;
        on: boolean; onclick: () => void; children?: Snippet;
    } = $props();
</script>

<div class="choice" class:on>
    <button type="button" class="obc-item" aria-pressed={on} {onclick}><Icon name={icon} {path} size={18} /><span class="label">{label}</span>{#if on}<Icon name="check" size={16} />{/if}</button>
    {#if on && children}<div class="under" transition:unfold>{@render children()}</div>{/if}
</div>

<style>
    .choice {
        margin: 0 -8px;
    }
    button {
        display: flex;
        align-items: center;
        gap: 10px;
        padding: 0 10px;
        font: 600 15px/1.3 var(--sans);
    }
    button:focus-visible {
        outline: 2px solid var(--ink);
        outline-offset: -2px;
    }
    button > :global(svg) {
        flex: none;
    }
    .label {
        flex: 1;
        min-width: 0;
    }
    .under {
        padding: 6px 10px 10px 38px;
    }
</style>
