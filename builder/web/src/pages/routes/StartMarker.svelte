<script lang="ts">
    import { Marker, type Map } from 'maplibre-gl';
    import Icon from '../../lib/ui/Icon.svelte';
    import type { MapOverlay } from './RoutesMap.svelte';

    let { map, start }: { map: Map; start: NonNullable<MapOverlay['start']> } = $props();
    // A catalogue refresh can replace start mid-drag without changing either coordinate.
    const lon = $derived(start.at[0]), lat = $derived(start.at[1]), pinned = $derived(start.pinned);

    function attach(element: HTMLButtonElement) {
        // Leave the pinned car park or lift clickable for its own actions.
        const marker = new Marker({ element, anchor: 'bottom', draggable: true });
        $effect(() => { marker.setOffset([0, pinned ? -16 : -10]); });
        $effect(() => { marker.setLngLat([lon, lat]); });
        marker.setLngLat(start.at).addTo(map);
        marker.on('dragend', () => start.move(marker.getLngLat().toArray()));
        return { destroy: () => marker.remove() };
    }
</script>

<button type="button" class="start obc-key obc-small obc-amber" class:pinned={start.pinned} use:attach
    title="Click or drag to move the start" aria-label="Move start"
    onclickcapture={event => { event.stopPropagation(); start.move(); }}>
    Start <Icon name="pencil" size={14} />
</button>

<style>
    .start.obc-key {
        gap: 5px;
        padding: 0 8px;
        border-color: var(--on-amber);
        cursor: grab;
        /* MapLibre positions the marker with a transform on every move. */
        transition: translate var(--press) var(--arrive), background-color var(--tint) var(--arrive);
    }
    .start:active { cursor: grabbing; translate: 0 2px; }
    .start:not(.pinned)::after {
        content: "";
        position: absolute;
        box-sizing: border-box;
        top: calc(100% + 4px);
        width: 14px;
        height: 14px;
        border: 2px solid var(--panel);
        border-radius: 50%;
        background: var(--rust);
    }
</style>
