<!-- The map of the Routes page: the lines of the shown routes or rides on the relief from zoom 8, bubbles with a count
     below it, and the selected ones wide at each zoom. Signed routes and trails show their lines at each zoom, with no
     bubble. The lines of the hovered row draw over the others, and the hovered and the selected route show where they
     start and which way they go. -->
<script lang="ts" module>
    import type { FeatureCollection as Features } from 'geojson';
    import type * as gl from 'maplibre-gl';

    import type { Choice } from './MapChoice.svelte';

    export interface MapOverlay {
        start?: { at: [number, number]; pinned: boolean; move(at?: [number, number]): void };
        lineTip(id: string): { title: string; text: string } | undefined;
        /** The features of the source `overlay`, for the lead line of the lit row. */
        data(hovered: string | undefined): Features;
        /** Adds the layers of the source `overlay` and their images to a new style. `colour` reads a colour of the theme. */
        add(map: gl.Map, colour: (name: string) => string): void;
        /** The layers whose features have an `id` that takes a click and shows a tip. */
        hit: string[];
        choice(id: string): Choice | undefined;
    }
</script>

<script lang="ts">
    import MapChoice from './MapChoice.svelte';
    import StartMarker from './StartMarker.svelte';
    import CreditText from '../../components/planner/CreditText.svelte';
    import { onMount, untrack } from 'svelte';
    import * as maplibregl from 'maplibre-gl';
    import 'maplibre-gl/dist/maplibre-gl.css';
    import type { Feature, FeatureCollection, LineString, MultiLineString, Point } from 'geojson';
    import { basemapStyle } from '../../lib/planner/map-style';
    import { ClosedAttribution, styleConfig, useMapProtocols } from '../../lib/planner/map-setup';
    import { showRelief, terrainRetry } from '../../lib/planner/map-terrain';
    import { SIGNED_GROUND } from '../../lib/planner/route-colors';
    import type { Coordinate } from '../../lib/planner/geo';
    import { speed, still as reducedMotion, travel } from '../../lib/ui/motion';
    import { appearance } from '../../lib/theme.svelte';
    import { lineColor, type Box, type Item } from './filter';
    import { chevronImage, startOf } from './start';

    let { items, shown, selected, marked = [], look = 'route', covered = 0, credits = [], together = id => [id], hovered, onhover, onselect, onview, fit, place, borders, overlay, pick }: {
        items: Item[];
        /** The items of the list. The map draws only these, and the bubbles count only these. */
        shown: Item[];
        selected: string[];
        /** Lines drawn as selected that the map never moves to: a trail and its parts. */
        marked?: string[];
        /** `signed`: signed routes of the catalog and trails, each in its own colour. Their lines show at each zoom, with
         * no bubble: Explore lists single routes only in views where their lines can be read, so a bubble would count a
         * list that is already out of date. */
        look?: 'route' | 'ride' | 'signed';
        /** The height in pixels of the bottom of the map that the selected card covers, null until measured. */
        covered?: number | null;
        /** The credits after the map's own: of the picture of the selected card, which shows none of its own, and of the
         * sources of the routes. */
        credits?: string[];
        /** The lines of the row of a line: the rides of its row, or the line alone. The first is the lead line, which
         * has the start mark. */
        together?: (id: string) => string[];
        /** The lead line of the row that the map lights. */
        hovered?: string;
        /** The line under the pointer, or undefined when the pointer leaves the lines or the map moves under it. */
        onhover?: (id: string | undefined) => void;
        /** Undefined after a click on the map where no route is. */
        onselect: (id: string | undefined) => void;
        /** The first view, and then each view in which the map is still for `STILL_MS`. */
        onview: (view: Box) => void;
        /** A change fits the map to the shown items. */
        fit: number;
        /** A new place moves the map: a box of some size fits the map with `padding` pixels on each side, a point shows at
         * zoom 12. */
        place?: { lon: number; lat: number; box?: Box; padding?: number };
        /** A white dot with a ring in `colour` at each point, over the lines, such as the stage borders of a trail. The map
         * reads them when it adds its layers. A map with them shows no start mark: the dots mark where the lines start. */
        borders?: { points: Coordinate[]; colour: string };
        overlay?: MapOverlay;
        /** While set, a click on the map gives its point and selects nothing; `text` says so over the map. */
        pick?: { text: string; cancel: () => void; onpick: (at: Coordinate) => void };
    } = $props();

    const LINE_ZOOM = 8;
    const LINE_LAYERS = ['casing', 'signed-casing', 'routes', 'routes-hit'];
    /** A zoom in steps ends a move after each step. The page gets the view of a still map, so that such a gesture gives
     * one view, at its end. */
    const STILL_MS = 100;
    let container: HTMLElement = $state()!;
    let map = $state.raw<maplibregl.Map>(), ready = $state(false), loaded = $state(false);
    let highlights: maplibregl.Point[] = [];
    let tip = $state.raw<{ x: number; y: number; title: string; text?: string }>();
    let popup = $state.raw<{ x: number; y: number; choice: Choice; overlay: MapOverlay; route?: { title: string; open(): void } }>();
    const theme = $derived(appearance.dark ? 'dark' : 'light');
    let styled: typeof theme, styledLook: typeof look, fitted = 0;
    /** The credits of the terrain and `credits`, which open with the credit of the map. */
    let moreCredits: HTMLElement;
    const more = $derived([...new Set([styleConfig.terrain_attribution, ...credits].filter(Boolean))]);

    const pairs = (line: number[]) => Array.from({ length: line.length / 2 }, (_, i) => [line[2 * i], line[2 * i + 1]]);
    // All lines are in one source; a filter of the layers shows the shown ones, so a chip change sets no data.
    const colorOf = (item: Item) => item.kind === 'signed' || item.kind === 'trail' ? lineColor(item) : '';
    // A trail is one feature with a line for each piece of its far line.
    const lineOf = (item: Item, role?: 'hover'): Feature<LineString | MultiLineString>[] => item.summary
        ? [{ type: 'Feature', properties: { id: item.id, color: colorOf(item), role }, geometry: item.kind === 'trail'
            ? { type: 'MultiLineString', coordinates: item.pieces }
            : { type: 'LineString', coordinates: pairs(item.summary.line) } }]
        : [];
    const lines = $derived<FeatureCollection<LineString | MultiLineString>>({ type: 'FeatureCollection', features: items.flatMap(item => lineOf(item)) });
    const itemOf = $derived(new Map(items.map(item => [item.id, item])));
    /** The lit row draws only the lines that the map shows: a chip that hides a line under a still pointer hides its copy. */
    const shownIds = $derived(new Set(shown.map(item => item.id)));
    /** The few features that the hover look and the start mark draw: copies of the lines of the hovered row, and the start
     * of the lead line of the hovered and of the selected row. A trail has no start: its far pieces have no order. */
    const focusData = $derived.by<FeatureCollection>(() => {
        const lit = hovered === undefined ? [] : together(hovered).filter(id => shownIds.has(id));
        const features: Feature[] = lit.flatMap(id => { const item = itemOf.get(id); return item ? lineOf(item, 'hover') : []; });
        for (const id of borders ? [] : new Set([hovered !== undefined && shownIds.has(hovered) ? hovered : undefined, selected[0]])) {
            const item = id === undefined ? undefined : itemOf.get(id), start = item?.summary && item.kind !== 'trail' ? startOf(item.summary.line) : undefined;
            if (start) features.push({ type: 'Feature', properties: { color: colorOf(item!), role: 'start', bearing: start.bearing }, geometry: { type: 'Point', coordinates: start.at } });
        }
        return { type: 'FeatureCollection', features };
    });
    // The bubbles cluster the middle points of the shown items only, so a bubble counts no hidden route.
    const middles = $derived<FeatureCollection<Point>>({ type: 'FeatureCollection', features: shown.flatMap(({ summary }) => {
        if (!summary) return [];
        const i = Math.floor(summary.line.length / 4) * 2;
        return [{ type: 'Feature', properties: {}, geometry: { type: 'Point', coordinates: [summary.line[i], summary.line[i + 1]] } }];
    }) });
    const shownFilter = $derived<maplibregl.FilterSpecification>(['in', ['get', 'id'], ['literal', shown.map(item => item.id)]]);
    const selectedFilter = $derived<maplibregl.FilterSpecification>(['in', ['get', 'id'], ['literal', [...selected, ...marked]]]);
    /** The width of a signed line: thin where a wide view shows many routes, wider where the rider follows one. `edge`
     * is the light edge of the dark theme, on both sides. */
    const signedWidth = (edge = 0): maplibregl.ExpressionSpecification => ['interpolate', ['linear'], ['zoom'],
        9, 2 + edge, 12, 3 + edge, 15, 4 + edge];
    /** All matches share one weight until the rider focuses a route. */
    function signedOpacity(dim: boolean): number | maplibregl.ExpressionSpecification {
        if (!overlay) return dim ? 0.35 : 0.9;
        if (dim || (hovered && shownIds.has(hovered))) return 0.22;
        return ['interpolate', ['linear'], ['zoom'], 9, 0.68, 12, 0.9];
    }

    function addLayers() {
        if (!map) return;
        const style = getComputedStyle(container), color = (name: string) => style.getPropertyValue(name).trim();
        const round = { 'line-join': 'round', 'line-cap': 'round' } as const, ride = untrack(() => look) === 'ride';
        const signed = untrack(() => look) === 'signed', dim = untrack(() => selected.length + marked.length) > 0, minzoom = signed ? 0 : LINE_ZOOM;
        const line: maplibregl.ExpressionSpecification | string = signed ? ['get', 'color'] : color(ride ? '--ride' : '--route');
        // The set of route colours is too dark for the dark map, so a signed line there has a light edge.
        const edge = signed && untrack(() => theme) === 'dark' ? SIGNED_GROUND : color('--panel');
        map.addSource('routes', { type: 'geojson', data: untrack(() => lines) });
        const shownNow = untrack(() => shownFilter), selectedNow = untrack(() => selectedFilter);
        if (ride) {
            map.addLayer({ id: 'casing', type: 'line', source: 'routes', minzoom, filter: shownNow, layout: round,
                paint: { 'line-color': color('--panel'), 'line-width': 6 } });
        }
        if (edge === SIGNED_GROUND) {
            map.addLayer({ id: 'signed-casing', type: 'line', source: 'routes', minzoom, filter: shownNow, layout: round,
                paint: { 'line-color': edge, 'line-width': signedWidth(2), 'line-opacity': signedOpacity(dim) } });
        }
        map.addLayer({ id: 'routes', type: 'line', source: 'routes', minzoom, filter: shownNow, layout: round,
            paint: { 'line-color': line, 'line-width': signed ? signedWidth() : 3, 'line-opacity': ride ? 1 : signed ? signedOpacity(dim) : 0.75 } });
        // A wide line with no colour, so a click near a line selects it.
        map.addLayer({ id: 'routes-hit', type: 'line', source: 'routes', minzoom, filter: shownNow, layout: round,
            paint: { 'line-color': '#000', 'line-width': 14, 'line-opacity': 0 } });
        // The hover look and the start mark draw only the features of `focus`, so their frame cost does not grow with
        // the routes in view.
        map.addSource('focus', { type: 'geojson', data: untrack(() => focusData) });
        const role = (name: string): maplibregl.FilterSpecification => ['==', ['get', 'role'], name];
        map.addLayer({ id: 'hover-casing', type: 'line', source: 'focus', minzoom, filter: role('hover'), layout: round,
            paint: { 'line-color': edge, 'line-width': 8 } });
        map.addLayer({ id: 'hover', type: 'line', source: 'focus', minzoom, filter: role('hover'), layout: round,
            paint: { 'line-color': line, 'line-width': 4 } });
        map.addLayer({ id: 'selected-casing', type: 'line', source: 'routes', filter: selectedNow, layout: round,
            paint: { 'line-color': edge, 'line-width': 9 } });
        map.addLayer({ id: 'selected', type: 'line', source: 'routes', filter: selectedNow, layout: round,
            paint: { 'line-color': line, 'line-width': 5 } });
        const dots = untrack(() => borders);
        if (dots) {
            const features = dots.points.map((point): Feature<Point> => ({ type: 'Feature', properties: {}, geometry: { type: 'Point', coordinates: point } }));
            map.addSource('borders', { type: 'geojson', data: { type: 'FeatureCollection', features } });
            map.addLayer({ id: 'borders', type: 'circle', source: 'borders',
                paint: { 'circle-radius': 4, 'circle-color': '#fff', 'circle-stroke-width': 2.5, 'circle-stroke-color': dots.colour } });
        }
        // A new style drops the images of the last one.
        if (!map.hasImage('obc-start-arrow')) map.addImage('obc-start-arrow', chevronImage(), { pixelRatio: 2 });
        map.addLayer({ id: 'start-dot', type: 'circle', source: 'focus', minzoom, filter: role('start'),
            paint: { 'circle-radius': 5, 'circle-color': '#fff', 'circle-stroke-width': 3, 'circle-stroke-color': line } });
        // The offset turns with the icon and is in units of its size: the arrow sits 14 px ahead of the dot at each zoom.
        map.addLayer({ id: 'start-arrow', type: 'symbol', source: 'focus', minzoom, filter: role('start'),
            layout: { 'icon-image': 'obc-start-arrow', 'icon-size': 0.9, 'icon-rotate': ['get', 'bearing'], 'icon-rotation-alignment': 'map',
                'icon-offset': [0, -14 / 0.9], 'icon-allow-overlap': true, 'icon-ignore-placement': true } });
        if (!signed) {
            map.addSource('middles', { type: 'geojson', data: untrack(() => middles), cluster: true, clusterMaxZoom: LINE_ZOOM - 1, clusterRadius: 48 });
            map.addLayer({ id: 'bubbles', type: 'circle', source: 'middles', maxzoom: LINE_ZOOM,
                paint: { 'circle-color': line, 'circle-radius': 13, 'circle-stroke-color': color('--panel'), 'circle-stroke-width': 3 } });
            map.addLayer({ id: 'bubble-count', type: 'symbol', source: 'middles', maxzoom: LINE_ZOOM,
                layout: { 'text-field': ['coalesce', ['get', 'point_count_abbreviated'], '1'], 'text-font': ['Noto Sans Regular'], 'text-size': 12, 'text-allow-overlap': true },
                paint: { 'text-color': '#fff' } });
        }
        // The overlay adds its layers to this source when it comes.
        map.addSource('overlay', { type: 'geojson', data: { type: 'FeatureCollection', features: [] } });
        ready = true;
    }

    function fitShown() {
        const bounds = new maplibregl.LngLatBounds();
        for (const { summary } of untrack(() => shown)) if (summary) bounds.extend(summary.bounds);
        if (bounds.isEmpty() || !map) return;
        const { clientWidth: width, clientHeight: height } = container, side = Math.min(48, width / 8);
        // The bottom keeps the room of the selected card.
        map.fitBounds(bounds, { padding: { top: side, left: side, right: side, bottom: Math.min(160, height / 3) }, maxZoom: 13, animate: false });
    }

    // Only a move outside inspection replaces the search area. Another route may interrupt the return animation.
    let overview: { center: maplibregl.LngLat; zoom: number } | undefined;
    const inspection = { routeInspection: true };
    const cameraMotion = () => ({ duration: reducedMotion() || document.activeElement?.matches(':focus-visible') ? 0 : speed.unfold, easing: travel });
    function reveal(ids: string[], bottom: number) {
        const bounds = new maplibregl.LngLatBounds();
        for (const { id, summary } of untrack(() => items)) if (summary && ids.includes(id)) bounds.extend(summary.bounds);
        const { clientWidth: width, clientHeight: height } = container, side = Math.min(48, width / 8);
        if (bounds.isEmpty() || !map || height - bottom < 2 * side) return;
        if (overlay) {
            overview ??= { center: map.getCenter(), zoom: map.getZoom() };
            map.fitBounds(bounds, { padding: { top: Math.min(68, (height - bottom) / 3), left: side, right: side, bottom: bottom + side / 2 },
                maxZoom: Math.max(map.getZoom(), 14), linear: true, ...cameraMotion() }, inspection);
            return;
        }
        const sw = map.project(bounds.getSouthWest()), ne = map.project(bounds.getNorthEast());
        if (sw.x >= 0 && ne.x <= width && ne.y >= 0 && sw.y <= height - bottom) return;
        map.fitBounds(bounds, { padding: { top: side, left: side, right: side, bottom: bottom + side / 2 }, maxZoom: map.getZoom() });
    }

    const view = (): Box => {
        const b = map!.getBounds();
        return [b.getWest(), b.getSouth(), b.getEast(), b.getNorth()];
    };

    async function zoomIn(event: maplibregl.MapLayerMouseEvent) {
        const bubble = event.features?.[0];
        if (!bubble || bubble.geometry.type !== 'Point') return;
        const cluster = bubble.properties.cluster_id as number | undefined;
        const zoom = cluster === undefined ? LINE_ZOOM : await map!.getSource<maplibregl.GeoJSONSource>('middles')!.getClusterExpansionZoom(cluster);
        map!.easeTo({ center: bubble.geometry.coordinates as [number, number], zoom: Math.max(zoom, map!.getZoom() + 1) });
    }

    onMount(() => {
        useMapProtocols();
        styledLook = look;
        const created = new maplibregl.Map({
            container, style: basemapStyle(styled = theme, styleConfig, 'contours'), bounds: styleConfig.bounds,
            attributionControl: false, maxPitch: 0, renderWorldCopies: false, zoomLevelsToOverscale: undefined,
        });
        // The selected card covers the bottom of the map.
        created.addControl(new ClosedAttribution(), 'top-left');
        created.addControl({ onAdd: () => moreCredits, onRemove: () => moreCredits.remove() }, 'top-left');
        created.addControl(new maplibregl.NavigationControl({ showCompass: false }), 'top-right');
        created.dragRotate.disable();
        created.touchZoomRotate.disableRotation();
        created.on('style.load', () => created.once('idle', () => showRelief(created, true)));
        created.on('style.load', addLayers);
        // The page gets its first view with the style: the load of the map waits for each tile of the view.
        created.once('style.load', () => onview(view()));
        created.on('load', () => { loaded = true; });
        let still: ReturnType<typeof setTimeout> | undefined;
        created.on('movestart', event => {
            popup = undefined;
            if ('routeInspection' in event) return;
            overview = undefined;
            clearTimeout(still);
        });
        created.on('moveend', event => {
            if ('routeInspection' in event) return;
            clearTimeout(still);
            const bounds = view();
            still = setTimeout(() => onview(bounds), STILL_MS);
        });
        /** The first feature of `layers` at a point. */
        const featureAt = (at: maplibregl.PointLike, layers: string[]) => {
            const present = layers.filter(layer => created.getLayer(layer));
            return present.length ? created.queryRenderedFeatures(at, { layers: present })[0] : undefined;
        };
        // MapLibre includes the entire label in a symbol hit. A name crossing a route must leave the line clickable.
        const markerAt = (at: maplibregl.Point) => {
            const feature = overlay && featureAt(at, overlay.hit);
            if (feature?.geometry.type !== 'Point') return;
            const centre = created.project(feature.geometry.coordinates as Coordinate);
            return at.dist(centre) <= 13 ? feature : undefined;
        };
        created.getCanvas().addEventListener('keydown', event => {
            if (event.key === 'Enter' && pick) pick.onpick(created.getCenter().toArray());
        });
        created.on('click', event => {
            tip = undefined;
            if (pick) return pick.onpick([event.lngLat.lng, event.lngLat.lat]);
            const marker = markerAt(event.point);
            const line = featureAt(event.point, ['routes-hit']);
            if (overlay && marker) {
                const choice = overlay.choice(String(marker.properties.id));
                // A station can sit directly on a route. Keep that route reachable underneath the symbol.
                const id = line?.properties.id;
                const title = id && !selected.includes(id) && overlay.lineTip(id)?.title;
                const route = title ? { title, open: () => onselect(id) } : undefined;
                if (choice) popup = { x: event.point.x, y: event.point.y, overlay, choice, route };
                return;
            }
            if (popup) {
                popup = undefined;
                if (!line) return;
            }
            if (line) onselect(line.properties.id);
            else if (!featureAt(event.point, ['selected-casing', 'bubbles'])) onselect(undefined);
        });
        created.on('click', 'bubbles', event => void zoomIn(event));
        for (const layer of ['routes-hit', 'bubbles']) {
            created.on('mouseenter', layer, () => { created.getCanvas().style.cursor = 'pointer'; });
            created.on('mouseleave', layer, () => { created.getCanvas().style.cursor = ''; });
        }
        // A tap moves a mouse too, and its line would stay lit.
        if (matchMedia('(hover: hover)').matches) {
            let sent: string | undefined;
            const hover = (id?: string) => {
                if (id !== sent) onhover?.(sent = id);
            };
            let from: maplibregl.Point | undefined;
            created.on('mousemove', ({ point, originalEvent }) => {
                if (pick || popup) return;
                if (overlay?.start && (originalEvent.target !== created.getCanvas() || originalEvent.buttons)) {
                    tip = from = undefined;
                    return hover();
                }
                const marker = markerAt(point);
                const line = featureAt(point, ['routes-hit'])?.properties.id;
                // Allow a 10 px detour on the way from the line to a highlight, with no deadline for a slow pointer.
                const origin = from;
                const crossing = origin && !line && highlights.some(to => origin.dist(point) + point.dist(to) <= origin.dist(to) + 10);
                if (!crossing && marker?.properties.level !== 'hot') {
                    from = line && overlay ? point : undefined;
                    hover(line);
                }
                if (!overlay) return;
                const about = marker ? { title: marker.properties.label } : line && !selected.includes(line) ? overlay.lineTip(line) : undefined;
                tip = about && { x: Math.min(Math.max(point.x, 130), container.clientWidth - 130), y: Math.max(point.y, 76), ...about };
                created.getCanvas().style.cursor = marker || line ? 'pointer' : '';
            });
            for (const event of ['mouseout', 'movestart'] as const) created.on(event, () => {
                tip = from = undefined;
                hover();
            });
        }
        const terrainError = terrainRetry(created);
        created.on('error', event => {
            console.warn(terrainError(event) ? 'Routes map terrain:' : 'Routes map:', event.error);
            // A failed tile draws no frame, and only a frame tells the map that it has loaded.
            created.triggerRepaint();
        });
        map = created;
        const resize = new ResizeObserver(() => created.resize());
        resize.observe(container);
        return () => { clearTimeout(still); resize.disconnect(); created.remove(); };
    });

    $effect(() => {
        if (map && (theme !== styled || look !== styledLook)) {
            styledLook = look;
            ready = false;
            map.setStyle(basemapStyle(styled = theme, styleConfig, 'contours'), { diff: false });
        }
    });
    $effect(() => {
        if (popup && (popup.overlay !== overlay || pick)) popup = undefined;
    });
    const picking = $derived(!!pick);
    $effect(() => {
        if (picking) map?.getCanvas().focus({ preventScroll: true });
    });
    $effect(() => {
        if (ready) map!.getSource<maplibregl.GeoJSONSource>('routes')?.setData(lines);
    });
    $effect(() => {
        if (ready) map!.getSource<maplibregl.GeoJSONSource>('focus')?.setData(focusData);
    });
    $effect(() => {
        if (!ready) return;
        const part = overlay;
        if (part && !map!.getLayer(part.hit[0])) {
            const style = getComputedStyle(container);
            part.add(map!, name => style.getPropertyValue(name).trim());
        }
        const data = part?.data(hovered);
        highlights = [];
        if (data && hovered) {
            const bounds = map!.getBounds();
            for (const { properties, geometry } of data.features) {
                if (properties?.level !== 'hot' || geometry.type !== 'Point') continue;
                const at = geometry.coordinates as Coordinate;
                if (bounds.contains(at)) highlights.push(map!.project(at));
            }
        }
        map!.getSource<maplibregl.GeoJSONSource>('overlay')?.setData(data ?? { type: 'FeatureCollection', features: [] });
    });
    $effect(() => {
        if (!ready) return;
        if (look !== 'signed') map!.getSource<maplibregl.GeoJSONSource>('middles')?.setData(middles);
        for (const layer of LINE_LAYERS) if (map!.getLayer(layer)) map!.setFilter(layer, shownFilter);
    });
    $effect(() => {
        if (!ready) return;
        for (const layer of ['selected-casing', 'selected']) if (map!.getLayer(layer)) map!.setFilter(layer, selectedFilter);
        if (look !== 'signed') return;
        for (const layer of ['signed-casing', 'routes']) if (map!.getLayer(layer)) map!.setPaintProperty(layer, 'line-opacity', signedOpacity(selected.length + marked.length > 0));
    });
    // A new selection or a new card height moves the map; a reload of the same selection does not, so a pan of the rider
    // stays.
    let revealed = '';
    $effect(() => {
        const ids = selected, bottom = covered, key = `${ids.join()}|${bottom}`;
        if (!ready) return;
        if (!ids.length) {
            if (revealed && overview) map!.easeTo({ ...overview, ...cameraMotion() }, inspection);
            revealed = '';
            return;
        }
        if (key === revealed || bottom === null) return;
        revealed = key;
        untrack(() => reveal(ids, bottom));
    });
    $effect(() => {
        const target = fit;
        if (!ready || target === fitted) return;
        fitted = target;
        fitShown();
    });
    // With no padding, a box that `onview` gave shows the same view again.
    $effect(() => {
        if (!map || !place) return;
        const { lon, lat, box: [west, south, east, north] = [lon, lat, lon, lat], padding = 0 } = place;
        if (west < east && south < north) map.fitBounds([[west, south], [east, north]], { padding, animate: false });
        else map.jumpTo({ center: [lon, lat], zoom: 12 });
    });
</script>

<div class="routes-map" class:picking data-loaded={loaded} bind:this={container}></div>
{#if map && overlay?.start && !pick}
    <!-- MapLibre reparents the dot. Keep a stable root for Svelte to remove with the edit action. -->
    <div><StartMarker {map} start={overlay.start} onopen={() => { popup = tip = undefined; }} /></div>
{/if}
{#if pick}
    <p class="pick obc-float" role="status">
        {pick.text}
        <button type="button" class="obc-key obc-quiet obc-small" onclick={pick.cancel}>Cancel</button>
        <!-- Losing canvas focus hides the hint. Cancel must stay under the pointer until release. -->
        <span>Arrows to pan, Enter to set</span>
    </p>
{/if}
{#if popup}
    <MapChoice {container} covered={covered ?? 0} x={popup.x} y={popup.y} choice={popup.choice} route={popup.route} close={() => popup = undefined} />
{:else if tip && !pick}
    <p class="tip obc-float" style:left="{tip.x}px" style:top="{tip.y}px"><b>{tip.title}</b>{tip.text ?? ''}</p>
{/if}
<!-- The map takes this box as a control, after its own credit. The credits of the terrain and `credits` open with the
     credit of the map, at its button. -->
<div class="maplibregl-ctrl more-credits" bind:this={moreCredits}>
    <p class="map-credit-text">{#each more as credit, i (i)}{#if i}{' · '}{/if}{#if credit.includes('<a ')}{@html credit}{:else}<CreditText text={credit} />{/if}{/each}</p>
</div>

<style>
    .routes-map {
        width: 100%;
        height: 100%;
        background: var(--parchment);
    }
    /* The credits wrap before they reach the zoom keys at the top right, and the keys that the page puts beside them
       (`--map-buttons`). */
    .routes-map :global(.maplibregl-ctrl-top-left) {
        right: calc(62px + var(--map-buttons, 0px));
    }
    /* The zoom buttons of MapLibre are two square keys, one on the other, 12 px from the corner. */
    .routes-map :global(.maplibregl-ctrl-top-right .maplibregl-ctrl-group) {
        margin: 12px 12px 0 0;
        border-radius: 0;
        background: none;
        box-shadow: none;
    }
    .routes-map :global(.maplibregl-ctrl-group button) {
        width: 38px;
        height: 38px;
        border: 1px solid var(--line);
        border-radius: var(--radius-control) var(--radius-control) 0 0;
        background-color: var(--key);
        transition: transform var(--press) var(--arrive), box-shadow var(--press) var(--arrive), background-color var(--tint) var(--arrive);
    }
    .routes-map :global(.maplibregl-ctrl-group button + button) {
        margin-top: -1px;
        border-top: 1px solid var(--line);
        border-radius: 0 0 var(--radius-control) var(--radius-control);
        box-shadow: 0 2px 0 var(--ledge);
    }
    .routes-map :global(.maplibregl-ctrl-group button:hover) {
        background-color: var(--key-over);
    }
    /* Pressed, the upper key goes down in place and the lower one goes down with its ledge, as joined keys of the page. */
    .routes-map :global(.maplibregl-ctrl-group button:active) {
        background-color: var(--sunken);
        box-shadow: inset 0 2px 0 var(--sunken-ledge);
    }
    .routes-map :global(.maplibregl-ctrl-group button + button:active) {
        transform: translateY(2px);
    }
    @media (prefers-reduced-motion: reduce) {
        .routes-map :global(.maplibregl-ctrl-group button) {
            transition-property: background-color;
        }
    }
    .routes-map :global(.maplibregl-ctrl-group button:focus-visible) {
        position: relative;
        outline: 2px solid var(--ink);
        outline-offset: 2px;
    }
    /* The ring of the page, not the glow of MapLibre; a pressed key keeps its inset. */
    .routes-map :global(.maplibregl-ctrl-group button:focus-visible:not(:active)) {
        box-shadow: none;
    }
    .routes-map :global(.maplibregl-ctrl-group button + button:focus-visible:not(:active)) {
        box-shadow: 0 2px 0 var(--ledge);
    }
    /* The icons of MapLibre are dark. */
    :global(:root[data-theme="dark"]) .routes-map :global(.maplibregl-ctrl-group .maplibregl-ctrl-icon) {
        filter: invert(1);
    }
    /* The other credits open and close with the credit of the map, under it. */
    .more-credits {
        clear: both;
        margin-left: 10px;
    }
    .more-credits p {
        display: none;
        margin: 0;
    }
    :global(.maplibregl-compact-show) + .more-credits p {
        display: block;
    }
    .picking :global(canvas) {
        cursor: crosshair !important;
    }
    .picking:has(:global(canvas:focus-visible))::after {
        content: "";
        position: absolute;
        top: 50%;
        left: 50%;
        transform: translate(-50%, -50%);
        width: 10px;
        height: 10px;
        border: 2px solid var(--panel);
        border-radius: 50%;
        background: var(--rust);
        pointer-events: none;
    }
    .pick span { display: none; color: var(--ink-soft); }
    @media (pointer: fine) {
        .picking:has(:global(canvas:focus-visible)) ~ .pick span { display: block; }
    }
    /* What floats over the map has the ink outline. */
    .pick, .tip {
        position: absolute;
        z-index: 2;
        margin: 0;
        font-size: 13px;
        pointer-events: none;
    }
    .pick {
        top: 12px;
        left: 50%;
        padding: 3px 4px 3px 10px;
        pointer-events: auto;
        white-space: nowrap;
        transform: translateX(-50%);
    }
    /* Over the point. */
    .tip {
        padding: 5px 10px;
        line-height: 1.35;
        white-space: nowrap;
        transform: translate(-50%, calc(-100% - 14px));
    }
    .tip b {
        display: block;
        max-width: 232px;
        overflow: hidden;
        text-overflow: ellipsis;
        font-weight: 700;
    }
</style>
