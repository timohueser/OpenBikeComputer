<script lang="ts">
    import { onMount } from 'svelte';
    import * as maplibregl from 'maplibre-gl';
    import TrailViewNeedle from './TrailViewNeedle.svelte';
    import { basemapStyle } from '../../lib/planner/map-style';
    import { appearance } from '../../lib/theme.svelte';
    import { styleConfig, useMapProtocols } from '../../lib/planner/map-setup';

    /** The basemap about the eye, turned with the view so that up is ahead, with a wedge at the eye and a needle that
     * points north. For orientation only. */
    let { lat, lon, heading }: { lat: number; lon: number; heading: number } = $props();

    let container: HTMLElement;
    let map = $state.raw<maplibregl.Map>();

    const theme = $derived(appearance.dark ? 'dark' : 'light');
    let shown: typeof theme;

    onMount(() => {
        useMapProtocols();
        const created = new maplibregl.Map({
            container, style: basemapStyle(shown = theme, styleConfig), center: [lon, lat], zoom: 13, bearing: heading,
            interactive: false, attributionControl: false, renderWorldCopies: false, fadeDuration: 0,
        });
        map = created;
        return () => created.remove();
    });
    $effect(() => {
        if (map && theme !== shown) map.setStyle(basemapStyle(shown = theme, styleConfig));
    });
    // A walk moves the eye and a look around turns it at each frame: the map moves, and paints again, only when the eye
    // moves a pixel on it or turns half a degree. It follows at once, as the view follows the hand.
    $effect(() => {
        if (!map) return;
        const eye = map.project([lon, lat]), centre = map.project(map.getCenter());
        const turn = Math.abs(((heading - map.getBearing()) % 360 + 540) % 360 - 180);
        if (Math.hypot(eye.x - centre.x, eye.y - centre.y) >= 1 || turn >= 0.5) map.jumpTo({ center: [lon, lat], bearing: heading });
    });
</script>

<div class="minimap obc-float" aria-hidden="true">
    <div class="map" bind:this={container}></div>
    <svg class="eye" viewBox="-15 -29 30 35">
        <path d="M0 0-14-24A28 28 0 0 1 14-24Z" />
        <circle r="5" />
    </svg>
    <svg class="north" viewBox="-13 -13 26 26">
        <g transform={`rotate(${-heading})`}><TrailViewNeedle length={10} width={3.5} hub={1.6} /></g>
    </svg>
</div>

<style>
    .minimap {
        position: absolute;
        left: max(12px, env(safe-area-inset-left));
        bottom: max(12px, env(safe-area-inset-bottom));
        width: 170px;
        height: 130px;
        overflow: hidden;
        background: var(--parchment);
        pointer-events: none;
    }
    /* The eye sits at 70 % of the height, so most of the map is what lies ahead: the centre of a map 1.4 times as high. */
    .map {
        position: absolute;
        inset: 0 0 auto;
        height: 140%;
    }
    .eye {
        position: absolute;
        top: 70%;
        left: 50%;
        width: 30px;
        height: 35px;
        margin: -29px 0 0 -15px;
        overflow: visible;
    }
    path {
        fill: var(--amber);
        stroke: var(--ink);
        stroke-width: 1.5;
        stroke-linejoin: round;
    }
    circle {
        fill: var(--ink);
        stroke: var(--panel);
        stroke-width: 2;
    }
    .north {
        position: absolute;
        top: 6px;
        right: 6px;
        box-sizing: border-box;
        width: 26px;
        height: 26px;
        border: 1px solid var(--line-strong);
        border-radius: 50%;
        background: var(--panel);
    }
    @media (max-width: 760px) {
        .minimap {
            width: 150px;
            height: 100px;
        }
    }
</style>
