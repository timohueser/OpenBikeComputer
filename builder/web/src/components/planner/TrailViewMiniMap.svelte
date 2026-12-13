<script lang="ts">
    import { onMount } from 'svelte';
    import * as maplibregl from 'maplibre-gl';
    import type { Coordinate } from '../../lib/planner/geo';
    import TrailViewNeedle from './TrailViewNeedle.svelte';
    import { basemapStyle } from '../../lib/planner/map-style';
    import { appearance } from '../../lib/theme.svelte';
    import { styleConfig, useMapProtocols } from '../../lib/planner/map-setup';

    /** The basemap about the eye, turned with the view so that up is ahead, with a wedge at the eye and a needle that
     * points north. For orientation only. */
    type Route = { line: Coordinate[] } & ({ colour: string } | { colours: readonly string[] });
    let { lat, lon, heading, routes }: { lat: number; lon: number; heading: number; routes: Route[] } = $props();

    // Join adjacent edges with the same colour. Moving the eye never rebuilds the line.
    const data = $derived.by((): GeoJSON.FeatureCollection<GeoJSON.LineString> => {
        const features: GeoJSON.Feature<GeoJSON.LineString>[] = [];
        for (const route of routes) {
            const { line } = route;
            const add = (colour: string, coordinates: Coordinate[]) =>
                features.push({ type: 'Feature', properties: { colour }, geometry: { type: 'LineString', coordinates } });
            if (line.length < 2) continue;
            if ('colour' in route) add(route.colour, line);
            else {
                let start = 0;
                for (let i = 1; i < line.length; i++) {
                    if (route.colours[i] === route.colours[start]) continue;
                    add(route.colours[start], line.slice(start, i + 1));
                    start = i;
                }
            }
        }
        return { type: 'FeatureCollection', features };
    });

    let container: HTMLElement;
    let map = $state.raw<maplibregl.Map>();

    const theme = $derived(appearance.dark ? 'dark' : 'light');
    const style = $derived.by(() => {
        const base = basemapStyle(theme, styleConfig);
        base.sources.route = { type: 'geojson', data };
        const layout = { 'line-cap': 'round', 'line-join': 'round' } as const;
        base.layers.push(
            { id: 'route-edge', type: 'line', source: 'route', layout, paint: { 'line-color': '#fff', 'line-width': 5 } },
            { id: 'route', type: 'line', source: 'route', layout, paint: { 'line-color': ['get', 'colour'], 'line-width': 3 } },
        );
        return base;
    });

    let shown: maplibregl.StyleSpecification;
    onMount(() => {
        shown = style;
        useMapProtocols();
        const created = new maplibregl.Map({
            container, style, center: [lon, lat], zoom: 13, bearing: heading,
            interactive: false, attributionControl: false, renderWorldCopies: false, fadeDuration: 0,
        });
        map = created;
        return () => created.remove();
    });
    $effect(() => {
        if (map && style !== shown) map.setStyle(shown = style);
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
