<script lang="ts">
    import Icon from '../../lib/ui/Icon.svelte';

    /** The title of the elevation drawer, which opens and closes it. `iconOnly` shows the chevron alone; the title stays for a screen reader and a pointer. */
    let { title, open, onToggle, iconOnly = false }: { title: string; open: boolean; onToggle: () => void; iconOnly?: boolean } = $props();
</script>

<button type="button" class:icon-only={iconOnly} aria-expanded={open} title={iconOnly ? title : open ? 'Close the drawer' : 'Open the drawer'} onclick={onToggle}>
    <Icon name="down" size={16} /><strong>{title}</strong>
</button>

<style>
    button { display: flex; align-items: center; gap: 6px; min-height: 28px; margin-left: -4px; padding: 0 6px 0 4px; border: 0; border-radius: var(--radius-control); background: none; color: var(--ink); font: 600 14px var(--sans); cursor: pointer; transition: background-color var(--tint) var(--arrive); }
    button :global(svg) { flex: none; color: var(--ink-soft); transition: transform var(--open) var(--arrive); }
    button[aria-expanded="false"] :global(svg) { transform: rotate(180deg); }
    button:hover { background: var(--tan-1); }
    button:hover :global(svg) { color: var(--ink); }
    strong { font-weight: 600; }
    /* The chevron stays at the content edge, in a target of 28 px. */
    .icon-only { justify-content: center; min-width: 28px; margin-left: -6px; padding: 0; }
    .icon-only strong { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
    @media (prefers-reduced-motion: reduce) { button :global(svg) { transition: none; } }
</style>
