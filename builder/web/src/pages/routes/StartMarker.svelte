<script lang="ts">
    import { Marker, type Map } from 'maplibre-gl';
    import Icon from '../../lib/ui/Icon.svelte';
    import type { MapOverlay } from './RoutesMap.svelte';

    let { map, start, onopen }: { map: Map; start: NonNullable<MapOverlay['start']>; onopen(): void } = $props();
    // A catalogue refresh can replace start mid-drag without changing either coordinate.
    const lon = $derived(start.at[0]), lat = $derived(start.at[1]), pinned = $derived(start.pinned);
    let dot: HTMLButtonElement, edit = $state<{ x: number; y: number }>();
    let dragged = false;

    function attach(element: HTMLButtonElement) {
        const marker = new Marker({ element, draggable: true });
        // Leave the pinned car park or lift clickable for its own actions.
        $effect(() => { marker.setOffset([0, pinned ? -34 : 0]); });
        $effect(() => { marker.setLngLat([lon, lat]); edit = undefined; });
        marker.setLngLat(start.at).addTo(map);
        marker.on('dragstart', () => { dragged = true; edit = undefined; });
        marker.on('dragend', () => start.move(marker.getLngLat().toArray()));
        return { destroy: () => marker.remove() };
    }

    function toggle(event: MouseEvent) {
        event.stopPropagation();
        if (dragged && event.detail) return;
        if (edit) { edit = undefined; return; }
        onopen();
        const box = dot.getBoundingClientRect(), container = map.getContainer().getBoundingClientRect();
        edit = { x: box.left + box.width / 2 - container.left, y: box.top + box.height / 2 - container.top };
    }

    function focus(button: HTMLButtonElement) {
        button.focus({ preventScroll: true });
        const close = () => { edit = undefined; };
        map.on('movestart', close);
        return { destroy: () => map.off('movestart', close) };
    }
</script>

<button type="button" class="start" bind:this={dot} use:attach aria-expanded={!!edit}
    title="Click to edit or drag to move the start" aria-label="Starting point"
    onpointerdowncapture={() => dragged = false}
    onmousedowncapture={event => { if (edit) event.preventDefault(); }} onclickcapture={toggle}></button>
{#if edit}
    <button type="button" class="move obc-key obc-small" use:focus
        style:left="clamp(68px, {edit.x}px, 100% - 68px)" style:top="{edit.y}px" class:below={edit.y < 68}
        onblur={() => edit = undefined}
        onkeydown={event => {
            if (event.key === 'Escape') {
                event.preventDefault();
                edit = undefined;
                dot.focus({ preventScroll: true });
            }
        }}
        onclick={() => start.move()}><Icon name="pencil" size={14} />Move start</button>
{/if}

<style>
    .start {
        display: grid;
        place-items: center;
        width: 32px;
        height: 32px;
        border: 0;
        border-radius: 50%;
        padding: 0;
        background: transparent;
        cursor: grab;
    }
    .start::before {
        content: "";
        box-sizing: border-box;
        width: 18px;
        height: 18px;
        border: 2px solid var(--on-amber);
        border-radius: 50%;
        background: var(--amber-over);
        box-shadow: 0 0 0 2px var(--on-place-dot), 0 2px 4px var(--on-amber);
        transition: scale var(--press) var(--arrive);
    }
    @media (hover: hover) and (pointer: fine) {
        .start:hover::before { scale: 1.15; }
    }
    .start:active { cursor: grabbing; }
    .start:active::before { scale: 0.9; }
    .move {
        position: absolute;
        z-index: 3;
        translate: -50% calc(-100% - 18px);
    }
    .move.below { translate: -50% 18px; }
    @media (pointer: coarse) {
        .start { width: 44px; height: 44px; }
        .move { min-height: 44px; }
    }
</style>
