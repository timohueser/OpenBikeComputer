/** The style config and the MapLibre worker and protocols that each map of the app needs. */
import * as maplibregl from 'maplibre-gl';
import mapWorkerUrl from 'maplibre-gl/dist/maplibre-gl-worker.mjs?worker&url';
import { ICON_PATHS } from '../ui/Icon.svelte';
import { Protocol } from 'pmtiles';
import { config } from './map-data';
import { terrainSource } from './map-terrain';
import { releaseProtocol, releaseUrl } from './release';

// MapLibre loads the release objects of the style through `releaseProtocol`.
export const styleConfig = { ...config, basemap: releaseUrl(config.basemap), glyphs: releaseUrl(config.glyphs), sprites: releaseUrl(config.sprites) };

/** The credits of a view of the map: the basemap (OSM data, its land cover, Protomaps), the terrain and `layers`. */
export const creditsWith = (layers: string[]) =>
    [...new Set([config.attribution, config.landcover_attribution ?? '', 'Protomaps', config.terrain_attribution, ...layers].filter(Boolean))];

/** The one terrain source of the app: each map with the relief shares its cache of terrain tiles. */
export const terrain = terrainSource(config.terrain);

export function markerIcon(path: string) {
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.setAttribute("viewBox", "0 0 24 24");
    svg.setAttribute("draggable", "false");
    svg.setAttribute("aria-hidden", "true");
    svg.setAttribute("fill", "none");
    svg.setAttribute("stroke", "currentColor");
    svg.setAttribute("stroke-width", "1.7");
    svg.setAttribute("stroke-linecap", "round");
    svg.setAttribute("stroke-linejoin", "round");
    const element = document.createElementNS("http://www.w3.org/2000/svg", "path");
    element.setAttribute("d", path);
    svg.append(element);
    return svg;
}

/** MapLibre's compact credits control, which starts closed and opens only at its button. */
export class ClosedAttribution extends maplibregl.AttributionControl {
    override onAdd(map: maplibregl.Map) {
        const control = super.onAdd(map);
        this._compactButton.append(markerIcon(ICON_PATHS.info));
        control.addEventListener('toggle', () => {
            this._compactButton.replaceChildren(markerIcon(control.hasAttribute('open') ? ICON_PATHS.close : ICON_PATHS.info));
        });
        return control;
    }

    constructor() {
        super({ compact: true });
        // MapLibre opens the control when its first text arrives, and closes it only on a drag. This wraps
        // `_updateCompact`, which MapLibre's documentation does not name; the credits test of shell.test.js guards it.
        const update = this._updateCompact;
        this._updateCompact = () => {
            const shown = this._container.classList.contains('maplibregl-compact-show');
            update();
            if (shown) return;
            this._container.classList.remove('maplibregl-compact-show');
            this._container.removeAttribute('open');
        };
    }
}

let registered = false;

/** Sets the worker of MapLibre and its protocols `pmtiles` and `release`, once for the page. */
export function useMapProtocols(): void {
    if (registered) return;
    registered = true;
    maplibregl.setWorkerUrl(mapWorkerUrl);
    maplibregl.addProtocol('pmtiles', new Protocol().tile);
    maplibregl.addProtocol('release', releaseProtocol);
}
