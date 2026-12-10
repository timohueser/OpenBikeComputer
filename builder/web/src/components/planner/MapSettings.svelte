<script lang="ts">
    import Icon from '../../lib/ui/Icon.svelte';
    import MapControlPanel from './MapControlPanel.svelte';
    import type { OverlayOptions } from '../../lib/planner/route-overlays';
    import type { DataLayer } from '../../lib/planner/layers/data-layer';
    import type { WayLayer } from '../../lib/planner/way-layers';

    let { contours = $bindable(), slopeAngle = $bindable(), mapOverlays = $bindable(), dataLayers = [], shownLayer = $bindable(''), ways = false, wayLayer = $bindable(null), theme = 'light' }: {
        /** The data layers of the region; the map shows one or none. */
        dataLayers?: DataLayer[];
        /** The id of the shown data layer, or '' for none. */
        shownLayer?: string;
        /** The release has the tiles of the ways; the map shows one layer of them or none. */
        ways?: boolean;
        wayLayer?: WayLayer | null;
        contours: boolean;
        slopeAngle: boolean;
        mapOverlays: OverlayOptions;
        theme?: 'light' | 'dark';
    } = $props();

    /** Crops of the planner map with one layer on, made by `tests/browser/planner/tile-pictures.mjs`. */
    const pictures = import.meta.glob<string>('./tiles/*.jpg', { eager: true, query: '?url', import: 'default' });

    interface Tile { id: string; label: string; on: boolean; toggle: () => void }

    const wayLayers = [{ id: 'steepness', label: 'Steepness' }, { id: 'trail-grade', label: 'Trail grade' }] as const;
    const networks = [{ id: 'cycling', label: 'Cycling' }, { id: 'hiking', label: 'Hiking' }, { id: 'mtb', label: 'MTB' }] as const;
    const rows = $derived<{ label: string; tiles: Tile[] }[]>([
        { label: 'Routes, one at a time', tiles: networks.map(({ id, label }) => ({ id, label, on: mapOverlays.network === id,
            toggle: () => mapOverlays = { ...mapOverlays, network: mapOverlays.network === id ? 'none' : id } })) },
        { label: 'Roads, one at a time', tiles: ways ? wayLayers.map(({ id, label }) => ({ id, label, on: wayLayer === id, toggle: () => wayLayer = wayLayer === id ? null : id })) : [] },
        { label: 'Conditions, one at a time', tiles: dataLayers.map(({ id, label }) => ({ id, label, on: shownLayer === id, toggle: () => shownLayer = shownLayer === id ? '' : id })) },
        { label: 'Map', tiles: [
            { id: 'contours', label: 'Contours', on: contours, toggle: () => contours = !contours },
            { id: 'slope-angle', label: 'Slope angle', on: slopeAngle, toggle: () => slopeAngle = !slopeAngle },
            { id: 'closures', label: 'Closures', on: mapOverlays.access, toggle: () => mapOverlays = { ...mapOverlays, access: !mapOverlays.access } },
        ] },
    ].filter(row => row.tiles.length));
</script>

<MapControlPanel label="Map settings">
    {#snippet button()}<Icon name="layers" />{/snippet}
    <div class="settings">
        {#each rows as row (row.label)}
            <div class="row" role="group" aria-label={row.label}>
                {#each row.tiles as tile (tile.id)}
                    {@const src = pictures[`./tiles/${tile.id}-${theme}.jpg`]}
                    <button type="button" class="tile" aria-pressed={tile.on} onclick={tile.toggle}>
                        {#if src}<img {src} alt="" draggable="false" />{:else}<span class="picture"></span>{/if}
                        {tile.label}
                        <span class="lit" aria-hidden="true"><Icon name="check" size={12} /></span>
                    </button>
                {/each}
            </div>
        {/each}
    </div>
</MapControlPanel>

<style>
    /* Three tiles of 96 px, narrower beside the keys on a phone. */
    .settings { display: grid; gap: 10px; box-sizing: border-box; width: 324px; max-width: calc(100vw - 77px); padding: 10px; }
    .row { display: grid; grid-template-columns: repeat(3, minmax(0, 96px)); gap: 8px; }
    .tile { position: relative; display: grid; justify-items: center; padding: 0; border: 0; background: none; color: var(--ink); font: 600 13px/1.25 var(--sans); text-align: center; cursor: pointer; }
    img, .picture { display: block; box-sizing: border-box; width: 100%; aspect-ratio: 96 / 62; margin-bottom: 3px; border: 1px solid var(--line-strong); border-radius: 4px; background: var(--parchment-2); object-fit: cover; }
    .tile:hover :is(img, .picture) { border-color: var(--ink-soft); }
    /* A layer that is on: an ink frame, and an amber disc with a tick at its corner. */
    .tile[aria-pressed="true"] :is(img, .picture) { border: 2px solid var(--ink); }
    .lit { position: absolute; top: -5px; right: -5px; display: none; place-items: center; box-sizing: border-box; width: 18px; height: 18px; border: 1.5px solid var(--ink); border-radius: 50%; background: var(--amber); color: var(--on-amber); }
    .lit :global(svg) { stroke-width: 3; }
    .tile[aria-pressed="true"] .lit { display: grid; }
</style>
