<script module lang="ts">
    import { MediaQuery } from 'svelte/reactivity';

    /** The width of a phone, made once a key asks for it. */
    let phone: MediaQuery | undefined;
</script>

<script lang="ts">
    import type { Snippet } from 'svelte';
    import Icon from './Icon.svelte';
    import { drop } from './motion';

    /** A key, such as "More" or "Places", and its menu. The menu is in the top layer, so no card cuts it: it opens
     * under its key and moves up or to the side where it would leave the window. A click outside the menu, Escape or
     * a new size of the window closes it. The key stays down while the menu is open, and comes up as the menu starts
     * to leave. */
    let { label, items, left = false, buttonClass = 'obc-key', icon, iconOnPhone = false }: {
        label: string;
        /** `rule` draws a line over the item; `checked` marks the chosen item of a choice; `danger` is an action that
         * removes something. `control` stands over the item: a control for it and the items after it, such as a
         * switch. A click on it keeps the menu open. */
        items: { label: string; note?: string; disabled?: boolean; rule?: boolean; checked?: boolean; danger?: boolean; control?: Snippet; run: () => void }[];
        /** The menu opens to the right of the key, not to its left. */
        left?: boolean;
        /** The classes of the key. */
        buttonClass?: string;
        /** The key shows this icon before its label, and no arrow; a square key shows the icon alone. */
        icon?: string;
        /** On a phone, the key is square and shows its icon alone. */
        iconOnPhone?: boolean;
    } = $props();
    /** The menu keeps EDGE_PX from the edges of the window and GAP_PX from its key, which is 2 px down while open. */
    const EDGE_PX = 8, GAP_PX = 6;
    let open = $state(false), root = $state<HTMLElement>(), button = $state<HTMLButtonElement>();
    const square = $derived(iconOnPhone && (phone ??= new MediaQuery('max-width: 760px')).current);

    function place(menu: HTMLElement) {
        menu.showPopover();
        // The offset size, as the transform of the start shrinks the bounding box.
        const from = button!.getBoundingClientRect(), width = menu.offsetWidth, height = menu.offsetHeight;
        const inside = (wanted: number, size: number, room: number) => Math.max(EDGE_PX, Math.min(wanted, room - EDGE_PX - size));
        menu.style.left = `${inside(left ? from.left : from.right - width, width, innerWidth)}px`;
        menu.style.top = `${inside(from.bottom + GAP_PX, height, innerHeight)}px`;
    }

    // In the capture phase, so that Escape closes the menu before anything under it, such as a selected part.
    function escape(event: KeyboardEvent) {
        if (!open || event.key !== 'Escape') return;
        event.preventDefault();
        open = false;
        button?.focus();
    }
</script>

<svelte:window onclick={event => { if (open && !root?.contains(event.target as Node)) open = false; }}
    onkeydowncapture={escape} onresize={() => open = false} />

<div class="menu" bind:this={root}>
    <button type="button" class={[buttonClass, { 'obc-square': square }]} bind:this={button} aria-expanded={open} onclick={() => open = !open}>
        {#if icon}<Icon name={icon} /><span class="name">{label}</span>{:else}{label}<Icon name="down" size={16} />{/if}
    </button>
    {#if open}
        <menu class="obc-float" class:left popover="manual" use:place out:drop={{ leave: true }}>
            {#each items as item (item.label)}
                <li class:rule={item.rule}>
                    {#if item.control}<div class="control">{@render item.control()}</div>{/if}
                    <button type="button" class:danger={item.danger} aria-current={item.checked || undefined} disabled={item.disabled} onclick={() => { open = false; button?.focus(); item.run(); }}>
                        <span>{item.label}{#if item.checked}<Icon name="check" size={16} />{/if}</span>
                        {#if item.note}<small>{item.note}</small>{/if}
                    </button>
                </li>
            {/each}
        </menu>
    {/if}
</div>

<style>
    .menu {
        position: relative;
    }
    .obc-square > .name {
        position: absolute;
        width: 1px;
        height: 1px;
        overflow: hidden;
        clip-path: inset(50%);
        white-space: nowrap;
    }
    /* `place` sets the left and the top edge. In a window lower than the menu, the menu scrolls. */
    menu {
        position: fixed;
        inset: auto;
        min-width: 190px;
        max-height: calc(100dvh - 16px);
        margin: 0;
        padding: 4px;
        overflow-y: auto;
        list-style: none;
        transform-origin: 100% 0;
        transition: opacity var(--open) var(--arrive), transform var(--open) var(--arrive);
    }
    menu.left {
        transform-origin: 0 0;
    }
    /* A menu that leaves follows a key that is up, and takes no click: an item does not run twice. */
    [aria-expanded="false"] + menu {
        pointer-events: none;
    }
    /* The menu grows from the corner of its key. */
    @starting-style {
        menu {
            opacity: 0;
            transform: translateY(-4px) scale(.96);
        }
    }
    @media (prefers-reduced-motion: reduce) {
        menu {
            transition-property: opacity;
            transition-duration: var(--tint);
        }
    }
    .control {
        padding: 3px 10px;
    }
    .rule {
        margin-top: 4px;
        padding-top: 4px;
        border-top: 1px solid var(--line);
    }
    menu button {
        display: flex;
        flex-direction: column;
        justify-content: center;
        width: 100%;
        min-height: 36px;
        padding: 4px 10px;
        border: 0;
        border-radius: 3px;
        background: none;
        color: var(--ink);
        font-weight: 600;
        text-align: left;
        white-space: nowrap;
        transition: background-color var(--tint) var(--arrive);
    }
    menu button:not(:disabled):hover, menu [aria-current="true"] {
        background: var(--tan-1);
    }
    menu button:disabled {
        color: var(--key-off);
    }
    menu .danger {
        color: var(--coral);
    }
    /* The check of the chosen item stands at the end of its row. */
    span {
        display: flex;
        align-items: center;
        gap: 10px;
    }
    span :global(svg) {
        margin-left: auto;
    }
    small {
        color: var(--ink-soft);
        font-size: 12px;
        font-weight: 400;
    }
</style>
