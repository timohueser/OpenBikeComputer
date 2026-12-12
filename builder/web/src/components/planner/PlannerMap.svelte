<script lang="ts">
    import { onMount, tick, untrack, type Snippet } from "svelte";
    import * as maplibregl from "maplibre-gl";
    import type { GeoJSONSource } from "maplibre-gl";
    import type { Feature, FeatureCollection, LineString, Polygon } from "geojson";
    import { ClosedAttribution, styleConfig, terrain, useMapProtocols } from "../../lib/planner/map-setup";
    import { config } from "../../lib/planner/map-data";
    import { regionPlace } from "../../lib/planner/config";
    import { terrainRetry } from "../../lib/planner/map-terrain";
    import "maplibre-gl/dist/maplibre-gl.css";
    import { firstSymbol, mapStyle, PLANNER_LINES, type Relief } from "../../lib/planner/map-style";
    import { mapIcon } from "../../lib/planner/map-icons";
    import { placeCategories, type PlaceCategory } from "../../lib/planner/poi-kinds";
    import { poiPlace } from "../../lib/planner/place-index";
    import { FIT_LEVEL, opens, type TilePlace } from "../../lib/planner/place-groups";
    import type { Place } from "../../lib/planner/editor";
    import { coordinateAt, kilometres, nearestOnScreen, nearestProgress, routeSlice } from "../../lib/planner/geo";
    import type { Coordinate, MapPoint, MapSegment, MapTown } from "../../lib/planner/map-types";
    import { grownHull, span } from "../../lib/planner/town-area";
    import { RouteOverlays, type AccessMode, type OverlayOptions, type OverlaySelection, type RouteHint } from "../../lib/planner/route-overlays";
    import type { DataLayer } from "../../lib/planner/layers/data-layer";
    import { SlopeAngle } from "../../lib/planner/layers/slope-angle";
    import { syncWays, type WayLayer } from "../../lib/planner/way-layers";
    import { nightView } from "../../lib/planner/view-change";
    import { mapCallout, type MapCallout } from "../../lib/planner/map-callout";
    import { dayGroups } from "../../lib/planner/day-groups";
    import { dayLook, pinLook, type Week } from "../../lib/planner/week";
    import { ICON_PATHS } from "../../lib/ui/Icon.svelte";
    import { speed, still, travel } from "../../lib/ui/motion";
    import { drawnStretch, lineFrom, lineTo } from "../../lib/planner/line-draw";
    import MapOverlayDetails from './MapOverlayDetails.svelte';
    import PlaceMarks from './PlaceMarks.svelte';
    import PlaceList from './PlaceList.svelte';

    let {
        segments = [], gaps = [], coordinates = [], highlightedLines = [], surfaceHighlight = false, points = [], action, selectedId = null, hoveredId = null, callout = null,
        drawing = null, highlightedPlaceIds = [], theme = "light", contours = true, slopeAngle = false, wayLayer = null, pickMode = false,
        routing = false, draw = false,
        showRoute = true, hoverProgress = null, center = [8.8, 48.65], zoom = 7,
        placeKinds = [], highlightedKind = null, mapOverlays = { network: 'none', access: false }, accessMode = 'cycling', routingPackage, dataLayer, bottomInset = 0, bottomKept = 0,
        onPick = null, part = null, week = null, activeNight = null, lit = null, towns = [], litStop = null,
        onStopHover, onStopOpen, onEmptyClick, onPointSelect, onPointHover, onPointMove, onPointPreview, onDayEndDrag, onLegClick, onInsert, onDrawn, onPlaceClick, onBounds, onRiderMove, onMoveStart, onZoom, onRouteHover, onDayClick, popup,
    }: {
        /**
         * While set, a click on the map or a pin goes to it alone, with the coordinate and its viewport point: no place,
         * line, overlay or route takes the click. Enter on the focused map gives it the map's centre.
         */
        onPick?: ((coordinate: Coordinate, point: [number, number]) => void) | null;
        segments?: MapSegment[];
        /** Dashed connectors from the route to points that it does not reach. */
        gaps?: Coordinate[][];
        coordinates?: Coordinate[]; highlightedLines?: Coordinate[][]; surfaceHighlight?: boolean; points?: MapPoint[]; action?: MapPoint["kind"];
        selectedId?: string | null; callout?: Coordinate | null; drawing?: string | null; highlightedPlaceIds?: string[];
        hoveredId?: string | null;
        /** The router works on a new line: the shown line is an earlier one and is pale. */
        routing?: boolean;
        /** The next new line draws itself from the start to the finish; otherwise it takes the place of the earlier one. */
        draw?: boolean;
        /** While picking, any map click places the overnight; the line takes no edits. */
        pickMode?: boolean; showRoute?: boolean; theme?: "light" | "dark"; contours?: boolean; slopeAngle?: boolean;
        /** The layer of the ways that the map draws; the trail grade follows the travel mode. */
        wayLayer?: WayLayer | null;
        /** The kinds of places that the map draws, and the one of them that it highlights. */
        placeKinds?: PlaceCategory[]; highlightedKind?: PlaceCategory | null;
        mapOverlays?: OverlayOptions;
        /** The region's data layers, the shown one if any, the layer date, and the shown layer's labels beside the overnight stops. */
        dataLayer?: { layers: DataLayer[]; shown?: DataLayer; date: string; notes?: { coordinate: Coordinate; text: string }[] };
        /** Height of a bar over the bottom of the map that fits and callouts keep clear of. */
        bottomInset?: number;
        /** Height of the part of that bar that stays when the rest gives way to a callout. */
        bottomKept?: number;
        /** Travel mode, independent of the network chosen for display. */
        accessMode?: AccessMode;
        /** Routing package of the shown route. Overlays from another package stay hidden. */
        routingPackage?: string;
        /** Route progress the elevation profile points at. */
        hoverProgress?: number | null;
        /** The part of the route the profile selects, as route progress; the rest of the line is pale. */
        part?: [number, number] | null;
        /** The week in focus of a long trip: the map draws its days in their colours and the other days quiet. */
        week?: Week | null;
        /** The riding day that the strip lights. */
        lit?: number | null;
        activeNight?: number | null;
        /** The towns of the open night, and the stop of that night that is lit: a town or the place of a lone pin. */
        towns?: MapTown[]; litStop?: string | null;
        /** The stop of the night under the pointer: a town by its area or its name, a lone place by its pin. */
        onStopHover?: (id: string | null) => void;
        /** A click on the area or the name of a town. */
        onStopOpen?: (id: string) => void;
        center?: Coordinate; zoom?: number;
        /** A click on no point or line; null outside the region. */
        onEmptyClick?: (coordinate: Coordinate | null) => void;
        onPointSelect?: (id: string) => void;
        onPointHover?: (id: string | null) => void;
        /** A pin drag; null ends the preview. */
        onPointPreview?: (id: string, coordinate: Coordinate | null) => void;
        onPointMove?: (id: string, coordinate: Coordinate) => void;
        onDayEndDrag?: (night: number, progress: number) => void;
        onLegClick?: (legEndId: string, coordinate: Coordinate) => void;
        onInsert?: (legEndId: string, coordinate: Coordinate) => void;
        onDrawn?: (legEndId: string, coordinates: Coordinate[]) => void;
        onPlaceClick?: (place: Place) => void;
        onBounds?: (bounds: [number, number, number, number], preserveSearch: boolean) => void;
        popup?: Snippet;
        /** The rider starts to move the map, by pointer, wheel or keyboard. */
        onRiderMove?: () => void;
        /** The map starts to move, by the rider or by the page. */
        onMoveStart?: () => void;
        /** The zoom of the map, at its start and at each change. */
        onZoom?: (zoom: number) => void;
        /** The place on the route under the pointer, as route progress, or null off the route. */
        onRouteHover?: (progress: number | null) => void;
        /** A click on the line of a day outside the week. */
        onDayClick?: (day: number) => void;
    } = $props();

    type LineHit = { legEndId: string; day: number; coordinate: Coordinate };
    const lineReach = 10;
    const sketchStep = 3;
    // The right inset keeps the route and callouts clear of the map controls.
    const controlsWidth = 68;
    const fitPadding = { top: 60, right: 90, bottom: 40, left: 40 };
    const calloutOffset = 20;
    // How far the area of a town reaches beyond its places, in px: the open town holds a pin for each place.
    const townGrowth = 15, openTownGrowth = 34;

    let container: HTMLDivElement;
    let frameWidth = $state(0);
    let frameHeight = $state(0);
    // The scale and attribution strip, or a bar over the bottom of the map.
    const strip = 48;
    const bottomClear = $derived(Math.max(strip, bottomInset + 12));
    // A status of the map stands over that bar, as far from it as one legend from the next.
    const statusBottom = $derived(`${Math.max(strip - 2, bottomInset + 8)}px`);
    let popupContent: HTMLDivElement;
    let map = $state.raw<maplibregl.Map>();
    let ready = $state(false);
    // True until the map has drawn its tiles and stopped moving.
    let loading = $state(true);
    let failure = $state("");
    let errorDetail = $state("");
    type Pin = { marker: maplibregl.Marker; button: HTMLButtonElement; key: string; point: MapPoint; draggable: boolean; title: string };
    const pins = new Map<string, Pin>();
    let settledZoom = $state(0);
    let madePins = $state.raw<Pin[]>([]);
    let draggingPin = $state(false);
    let calloutPopup: MapCallout | undefined;
    let relief: Relief;
    let appliedTheme: "light" | "dark";
    let fittedInitialRoute = false;
    let dragging = $state(false);
    // Raw: a deep proxy of the hit would make each read of its coordinate in the route search a proxy call.
    let hover = $state.raw<LineHit | null>(null);
    let overOverlay = $state(false);
    let overStop = $state<string | null>(null);
    const townNames = new Map<string, maplibregl.Marker>();
    let insertDot: maplibregl.Marker;
    let hoverDot: maplibregl.Marker;
    let press: { hit: LineHit; start: maplibregl.Point; moved: boolean } | null = null;
    let sketch: Coordinate[] | null = null;
    let sketchEnd: maplibregl.Point;
    // A finished drawing or insert must not also count as a click on the map.
    let consumedPress = false;
    let wholeRoute = false;
    let overlayLayer: RouteOverlays | undefined;
    // Terrain and overlays wait for the first complete basemap, so their downloads never delay it.
    let basemapComplete = false;
    let overlayStatus = $state('');
    let overlayRetry = $state(false);
    let overlaySelection = $state<OverlaySelection | null>(null);
    let routeHint = $state<RouteHint | null>(null);
    // The places of a mark that the callout lists, at the level of the click.
    let placeList = $state.raw<{ coordinate: Coordinate; places: TilePlace[]; opener: HTMLButtonElement; level: number } | null>(null);
    // The callout holds the list of a mark, else the overlay details at their click, else the popup of the page at `callout`.
    const calloutAt = $derived(placeList?.coordinate ?? overlaySelection?.coordinate ?? (popup ? callout : null));
    // A popup of the page at another place takes the callout from the list and the overlay details. The place is compared
    // by value: the page can pass an equal coordinate in a new array.
    const calloutPlace = $derived(callout?.join());
    $effect(() => { void calloutPlace; overlaySelection = null; placeList = null; });
    const picking = $derived(pickMode || !!onPick);

    function inspectOverlay(event: maplibregl.MapMouseEvent) {
        const selected = overlayLayer?.hit(event);
        if (!selected || drawing || picking) return;
        event.preventDefault();
        cancelGesture();
        consumedPress = true;
        overlayLayer?.hover();
        overlaySelection = selected;
        placeList = null;
    }

    /** The name of the basemap place nearest to `coordinate` within 5 km, such as a village or a hamlet, from the loaded tiles. */
    export function placeName(coordinate: Coordinate): string | undefined {
        let best: { name: string; km: number } | undefined;
        for (const feature of map?.querySourceFeatures("basemap", { sourceLayer: "places", filter: ["==", ["get", "kind"], "locality"] }) ?? []) {
            const name = feature.properties.name, at = feature.geometry.type === "Point" ? feature.geometry.coordinates as Coordinate : undefined;
            const km = at && kilometres(at, coordinate);
            if (name && km !== undefined && km < 5 && (!best || km < best.km)) best = { name, km };
        }
        return best?.name;
    }

    export function fitRoute() {
        if (!map || !coordinates.length) return;
        fitBounds(coordinates, 14, 0);
        wholeRoute = true;
    }

    export function showPlace(coordinate: Coordinate, detail: number) {
        if (!map) return;
        wholeRoute = false;
        // A tall map shows the place below the centre, so its callout opens above it; a short one keeps it centred.
        const height = map.getContainer().clientHeight - bottomClear;
        const below = (height >= 560 ? Math.min(150, height / 5) : 0) - bottomClear / 2;
        map.flyTo({ center: coordinate, zoom: detail, offset: [-25, below], duration: motionDuration() }, { preserveSearch: true });
    }

    export function fitCoordinates(region: Coordinate[], preserveSearch = false) {
        if (!map || !region.length) return;
        wholeRoute = false;
        fitBounds(region, 13, motionDuration(), preserveSearch);
    }

    /** Fits the places of a stop that opens, with room for the area of a town. */
    export function showStop(places: Coordinate[]) {
        if (!map || !places.length) return;
        wholeRoute = false;
        fitBounds(places, 13, motionDuration(), false, openTownGrowth);
    }

    /** Shows the end of a day and the places of the stops of its night, as `nightView` says. The fit leaves room for the
     * areas of the towns and their names, and goes no closer than zoom 13. */
    export function showNight(spot: Coordinate, towns: Coordinate[][]) {
        if (!map) return;
        const shown = nightView(paddedView(), spot, towns);
        if (shown.action === 'stay') return;
        wholeRoute = false;
        const [west, south, east, north] = shown.box;
        fitBounds([[west, south], [east, north]], 13, motionDuration(), false, 48);
    }

    /** Fits the line of a week, unless the padded view shows all of it. */
    export function showWeek(line: Coordinate[]) {
        if (!map || !line.length) return;
        // One pixel of slack: after "Show whole route" the route touches the padded view.
        const [west, south, east, north] = paddedView(1);
        if (!line.every(([lng, lat]) => lng >= west && lng <= east && lat >= south && lat <= north)) fitCoordinates(line);
    }

    /** The view inside the fit padding less `slack` pixels, clear of the controls and of a bar over the bottom, as
     * [west, south, east, north]. */
    function paddedView(slack = 0): [number, number, number, number] {
        const { clientWidth: width, clientHeight: height } = map!.getContainer(), { top, right, bottom, left } = padding();
        const northWest = map!.unproject([left - slack, top - slack]), southEast = map!.unproject([width - right + slack, height - bottom + slack]);
        return [northWest.lng, southEast.lat, southEast.lng, northWest.lat];
    }

    /** The coordinate under a viewport point, or null outside the map or the region. */
    export function coordinateAtScreen(x: number, y: number): Coordinate | null {
        const box = container.getBoundingClientRect();
        if (!map || x < box.left || x > box.right || y < box.top || y > box.bottom) return null;
        return place(map.unproject([x - box.left, y - box.top]));
    }

    /** Metres on the ground per CSS pixel at a latitude: the world is 512 px wide at zoom 0. */
    export function metresPerPixel(latitude: number): number {
        return map ? 40_075_016.686 * Math.cos(latitude * Math.PI / 180) / (512 * 2 ** map.getZoom()) : 0;
    }

    export function zoomBy(delta: number) {
        if (!map) return;
        wholeRoute = false;
        map.zoomTo(map.getZoom() + delta, { duration: motionDuration() });
    }

    let grown = false;
    // The map opens inside the region; once it has a size, it may show one region size around it, so that "Show whole
    // route" fits a trip that fills the region. In a hidden page MapLibre fits the region to 400 × 300 instead.
    function growBounds() {
        if (grown || !map || !container.clientWidth || !container.clientHeight) return;
        grown = true;
        const [west, south, east, north] = config.bounds, width = east - west, height = north - south;
        map.setMaxBounds([[Math.max(-180, west - width), Math.max(-85, south - height)], [Math.min(180, east + width), Math.min(85, north + height)]]);
    }
    // Every path that adds or moves something takes its place from here: nothing goes into the margin around the region.
    const place = (at: { lng: number; lat: number }) => regionPlace(config.bounds, at);
    const boundsOf = (region: Coordinate[]) => region.reduce((bounds, coordinate) => bounds.extend(coordinate), new maplibregl.LngLatBounds());
    const padding = () => ({ ...fitPadding, bottom: fitPadding.bottom + bottomInset });

    function fitBounds(region: Coordinate[], maxZoom: number, duration: number, preserveSearch = false, room = 0) {
        const { top, right, bottom, left } = padding();
        map!.fitBounds(boundsOf(region), { padding: { top: top + room, right: right + room, bottom: bottom + room, left: left + room }, maxZoom, duration }, { preserveSearch });
    }

    function motionDuration() {
        return window.matchMedia("(prefers-reduced-motion: reduce)").matches ? 0 : 400;
    }

    function lineFeature(input: Coordinate[], properties: Record<string, string | number> = {}): Feature<LineString> {
        // Svelte may proxy nested point arrays; worker messages require plain coordinate values.
        const plain = input.map(([longitude, latitude]) => [longitude, latitude]);
        return { type: "Feature", properties, geometry: { type: "LineString", coordinates: plain } };
    }

    function lineData(lines: Feature<LineString>[]): FeatureCollection<LineString> {
        return { type: "FeatureCollection", features: lines };
    }

    const gapLines = () => gaps.map(gap => lineFeature(gap, { leg: "gap" }));

    function tripData() {
        return lineData([...segments.map(({ coordinates, color, legEndId, leg, day }) => lineFeature(coordinates, { color, legEndId, leg, day })), ...gapLines()]);
    }

    // The layers of the line of the trip and their opacity, which goes to 30 % while the router works.
    const TRIP_LINES = [["trip-line", 1], ["trip-casing", 1], ["trip-casing-drawn", 1], ["trip-gap", 1], ["trip-rest", .65]] as const;
    // The router works, so the line that comes next is new.
    let waited = false;
    let drawFrame = 0;
    // The segments of the line that the map shows, to find what a new line changes.
    let shownLine: Coordinate[][] = [];

    /** Shows the line of the trip. Of a new line, the stretch that differs from the line before it and that the map
     * shows draws itself in `speed.draw`, the days in their colours; the rest and the gaps are there at once. */
    function showLine(drawn: boolean) {
        cancelAnimationFrame(drawFrame);
        const before = shownLine;
        shownLine = segments.map(segment => segment.coordinates);
        const source = map?.getSource("trip") as GeoJSONSource | undefined;
        if (!map || !source) return;
        const { clientWidth, clientHeight } = map.getContainer();
        const stretch = drawn && drawnStretch(shownLine, before.flat(), coordinate => { const { x, y } = map!.project(coordinate); return [x, y]; }, 1.5, [clientWidth, clientHeight]);
        if (!stretch) return source.setData(tripData());
        const { lines, from, to } = stretch, parts = segments.map((segment, index) => ({ segment, line: lines[index] })), rest = gapLines(), began = performance.now();
        const frame = (now: number) => {
            const t = (now - began) / speed.draw;
            if (t >= 1) {
                drawFrame = 0;
                return source.setData(tripData());
            }
            const at = from + travel(t) * (to - from);
            const shown = parts.flatMap(({ segment: { color, legEndId, leg, day }, line }) => [lineTo(line, at), lineFrom(line, to)].map(part => lineFeature(part, { color, legEndId, leg, day })));
            source.setData(lineData([...shown.filter(feature => feature.geometry.coordinates.length > 1), ...rest]));
            drawFrame = requestAnimationFrame(frame);
        };
        // The first frame now, so the old line never shows again.
        frame(began);
    }

    function highlightData() {
        const properties = surfaceHighlight ? { surface: 1 } : undefined;
        return lineData(highlightedLines.filter(line => line.length >= 2).map(line => lineFeature(line, properties)));
    }

    function restData() {
        const rest = part ? [routeSlice(coordinates, 0, part[0]), routeSlice(coordinates, part[1], 1)] : [];
        return lineData(rest.filter(line => line.length >= 2).map(line => lineFeature(line)));
    }

    function setSketch(line: Coordinate[]) {
        (map?.getSource("planner-sketch") as GeoJSONSource | undefined)?.setData(lineData(line.length < 2 ? [] : [lineFeature(line)]));
    }

    function fitInitialRoute() {
        if (fittedInitialRoute || !map || coordinates.length < 2) return;
        fittedInitialRoute = true;
        fitRoute();
    }

    /** The areas of the towns, under the route. A lit area is warm with a solid edge; the others have a dashed edge. */
    function installTowns() {
        if (!map || map.getSource("towns")) return;
        const dark = theme === "dark", ink = dark ? "#f2efe3" : "#1c1b14";
        const warm: maplibregl.ExpressionSpecification = ["get", "lit"], round = { "line-cap": "round", "line-join": "round" } as const;
        map.addSource("towns", { type: "geojson", data: lineData([]) });
        const labels = firstSymbol(map);
        map.addLayer({ id: PLANNER_LINES, type: "fill", source: "towns", paint: { "fill-color": ["case", warm, dark ? "#5a4622" : "#fff2d1", dark ? "#201f17" : "#ffffff"], "fill-opacity": ["case", warm, .82, .45] } }, labels);
        // MapLibre measures a dash in line widths, and a round cap adds half a width to each end.
        map.addLayer({ id: "towns-edge", type: "line", source: "towns", filter: ["!", warm], layout: round, paint: { "line-color": ink, "line-width": 2, "line-dasharray": [1.75, 3.25] } }, labels);
        map.addLayer({ id: "towns-edge-lit", type: "line", source: "towns", filter: warm, layout: round, paint: { "line-color": ink, "line-width": 2.5 } }, labels);
    }

    /** Draws each town as the hull of its places on the screen, grown by a fixed number of pixels, so the areas are drawn
     * again at each zoom. The name stands beside the middle of the area, on the side with more room. */
    function drawTowns() {
        const source = map?.getSource("towns") as GeoJSONSource | undefined;
        if (!map || !source) return;
        for (const [id, marker] of townNames) if (!towns.some(town => town.id === id)) { marker.remove(); townNames.delete(id); }
        const room = container.clientWidth - controlsWidth, features: Feature<Polygon>[] = [];
        for (const { id, name, places, open = false } of towns) {
            const ring = grownHull(places.map(place => map!.project(place)), open ? openTownGrowth : townGrowth);
            const ys = ring.map(point => point.y), middle = (Math.min(...ys) + Math.max(...ys)) / 2, [west, east] = span(ring, middle), left = west > room - east;
            const outline = ring.map(({ x, y }) => map!.unproject([x, y]).toArray());
            features.push({ type: "Feature", properties: { id, open, lit: open || id === litStop }, geometry: { type: "Polygon", coordinates: [[...outline, outline[0]]] } });
            let marker = townNames.get(id);
            if (!marker) {
                // The list holds each stop for the keyboard and for a screen reader.
                const element = Object.assign(document.createElement("div"), { className: "planner-map-town", ariaHidden: "true" });
                element.dataset.stop = id;
                townNames.set(id, marker = new maplibregl.Marker({ element, anchor: "left" }).setLngLat([0, 0]).addTo(map));
            }
            const element = marker.getElement();
            element.textContent = name;
            // The list of the open town holds its places.
            if (!open) element.append(Object.assign(document.createElement("em"), { textContent: String(places.length) }));
            element.classList.toggle("left", left);
            element.classList.toggle("lit", !open && id === litStop);
            element.classList.toggle("open", open);
            marker.setLngLat(map.unproject([left ? west - 5 : east + 5, middle]));
        }
        source.setData({ type: "FeatureCollection", features });
    }

    /** The town whose area is under a point of the map. The area takes the pointer from the line of the route under it. */
    function townAt(point: maplibregl.Point): string | null {
        return map?.getLayer("towns-fill") ? map.queryRenderedFeatures(point, { layers: ["towns-fill"], filter: ["!", ["get", "open"]] })[0]?.properties.id ?? null : null;
    }

    /** The stop of a night under the pointer: a town by its area or its name, a lone place by its pin. */
    function stopAt(event: maplibregl.MapMouseEvent): string | null {
        const target = event.originalEvent.target;
        if (drawing || picking || !(target instanceof Element)) return null;
        return target === map!.getCanvas() ? townAt(event.point) : target.closest<HTMLElement>("[data-stop]")?.dataset.stop ?? null;
    }

    // The look of each riding day that is set as a feature state of `trip`; a day with none is in its colour.
    const looks = new Map<number, ReturnType<typeof dayLook>>();

    function installRoute() {
        if (!map || map.getSource("trip")) return;
        const dark = theme === "dark";
        const casing = dark ? "#201f17" : "#ffffff";
        const round = { "line-cap": "round", "line-join": "round" } as const;
        // A feature state changes the paint of the loaded tiles; a new paint expression would load the whole line again.
        const look = (colour: unknown, quiet: unknown, lit = colour) => ["match", ["feature-state", "look"], "quiet", quiet, "lit", lit, colour] as maplibregl.ExpressionSpecification;
        const casingWidth = look(8, 5.5, 9);
        const labels = firstSymbol(map);
        map.addSource("trip-highlight", { type: "geojson", data: highlightData() });
        const amber = getComputedStyle(map.getContainer()).getPropertyValue("--amber").trim();
        map.addLayer({ id: "trip-highlight", type: "line", source: "trip-highlight", layout: round, paint: {
            "line-color": ["case", ["has", "surface"], amber, dark ? "#5a4622" : "#fbe6b8"],
            "line-width": ["case", ["has", "surface"], 16, 14],
        } }, labels);
        map.addSource("trip", { type: "geojson", data: tripData(), promoteId: "day" });
        looks.clear();
        map.addLayer({ id: "trip-casing", type: "line", source: "trip", filter: ["==", ["get", "leg"], "routed"], layout: round, paint: { "line-color": casing, "line-width": casingWidth } }, labels);
        map.addLayer({ id: "trip-casing-drawn", type: "line", source: "trip", filter: ["==", ["get", "leg"], "drawn"], layout: { "line-join": "round" }, paint: { "line-color": look(dark ? "#bdb47e" : "#5c5a2e", casing), "line-width": casingWidth, "line-dasharray": [1, 0.8] } }, labels);
        map.addLayer({ id: "trip-gap", type: "line", source: "trip", filter: ["==", ["get", "leg"], "gap"], paint: { "line-color": dark ? "#bdb47e" : "#5c5a2e", "line-width": 3, "line-dasharray": [1, 0.8] } }, labels);
        map.addLayer({ id: "trip-line", type: "line", source: "trip", filter: ["!=", ["get", "leg"], "gap"], layout: round, paint: { "line-color": look(["get", "color"], dark ? "#6f6a55" : "#a9a593"), "line-width": look(4, 2.5, 6) } }, labels);
        map.addSource("trip-rest", { type: "geojson", data: restData() });
        map.addLayer({ id: "trip-rest", type: "line", source: "trip-rest", layout: round, paint: { "line-color": casing, "line-width": 5, "line-opacity": .65 } }, labels);
        map.addSource("planner-sketch", { type: "geojson", data: lineData([]) });
        map.addLayer({ id: "planner-sketch", type: "line", source: "planner-sketch", layout: round, paint: { "line-color": dark ? "#f175c5" : "#cc2a93", "line-width": 3, "line-dasharray": [1.5, 1.5] } }, labels);
        syncRouteVisibility();
    }

    function syncRouteVisibility() {
        if (!map?.getLayer("trip-line")) return;
        for (const id of ["trip-line", "trip-casing", "trip-casing-drawn", "trip-gap", "trip-rest", "trip-highlight"]) {
            map.setLayoutProperty(id, "visibility", showRoute ? "visible" : "none");
        }
    }

    function syncTerrainAndOverlays() {
        if (basemapComplete) overlayLayer?.install(theme);
        syncTerrain();
    }

    // A hidden layer leaves its source unused, so MapLibre requests none of its tiles.
    function syncTerrain() {
        if (!map?.getLayer("relief")) return;
        for (const id of ["contour-lines", "contour-labels"]) map.setLayoutProperty(id, "visibility", basemapComplete && contours ? "visible" : "none");
        map.setLayoutProperty("relief", "visibility", basemapComplete ? "visible" : "none");
    }

    function reportView(event?: { type: string; preserveSearch?: boolean }) {
        if (!map) return;
        const bounds = map.getBounds();
        untrack(() => onBounds?.([bounds.getWest(), bounds.getSouth(), bounds.getEast(), bounds.getNorth()], !!event?.preserveSearch));
    }

    // The line of a day outside the week takes no edits: its shaping points are hidden, and it crosses the whole map, so
    // an insert drag would catch many pans. A press on it pans the map and a click opens its day.
    const quiet = (day: number) => dayLook(week, null, day) === "quiet";

    /** The nearest point on a leg within reach of a screen position. */
    function lineHit(point: maplibregl.Point): LineHit | null {
        if (!map || !showRoute || townAt(point)) return null;
        const best = nearestOnScreen(segments, coordinate => map!.project(coordinate), at => map!.unproject([at.x, at.y]).toArray(), point, lineReach, segment => quiet(segment.day));
        if (!best) return null;
        const at = map.unproject([best.x, best.y]);
        return { legEndId: best.line.legEndId, day: best.line.day, coordinate: [at.lng, at.lat] };
    }

    const level = () => Math.floor(map!.getZoom());
    const asPlace = (place: TilePlace) => poiPlace(place.id, place.kind, place.name, [place.lon, place.lat])!;

    /** A click on the places of a mark opens the place, lists the places in the callout, or fits the map to them. */
    function openMark(coordinate: Coordinate, places: TilePlace[], opener: HTMLButtonElement) {
        overlaySelection = null;
        // The popup of the page can stay at the same place, so its effect does not clear the list.
        placeList = null;
        const action = opens(places, level());
        if (action === "place") return onPlaceClick?.(asPlace(places[0]));
        const region = places.map((place): Coordinate => [place.lon, place.lat]);
        // A fit that reaches no finer level would ask for the same fit at the next click, so the list opens instead.
        const zoom = action === "zoom" ? map!.cameraForBounds(boundsOf(region), { padding: padding(), maxZoom: FIT_LEVEL })?.zoom ?? 0 : 0;
        if (Math.floor(zoom) > level()) {
            wholeRoute = false;
            fitBounds(region, FIT_LEVEL, motionDuration());
        } else placeList = { coordinate, places, opener, level: level() };
    }

    /** Closes the list and gives the focus back to its opener, or to the map when the opener is gone. */
    // Escape reaches the window listener before the list's own: the second call must not move the focus again.
    function closeList() {
        if (!placeList) return;
        const opener = placeList.opener;
        placeList = null;
        // A popup of the page that comes back focuses itself in its first frame; the opener takes the focus after it.
        tick().then(() => requestAnimationFrame(() => (opener?.isConnected ? opener : map?.getCanvas())?.focus({ preventScroll: true })));
    }

    function legEnds(legEndId: string): [Coordinate, Coordinate] {
        const legSegments = segments.filter((segment) => segment.legEndId === legEndId);
        return [legSegments[0].coordinates[0], legSegments.at(-1)!.coordinates.at(-1)!];
    }

    function pressMap(event: maplibregl.MapMouseEvent) {
        consumedPress = false;
        if (event.originalEvent.button !== 0 || event.originalEvent.target !== map?.getCanvas()) return;
        const coordinate: Coordinate = [event.lngLat.lng, event.lngLat.lat];
        if (drawing) {
            sketch = [coordinate];
            sketchEnd = event.point;
        } else if (!picking && (hover = lineHit(event.point)) && !quiet(hover.day)) {
            // Stops the map from panning: this press may drag a new point out of the line.
            event.preventDefault();
            press = { hit: hover, start: event.point, moved: false };
        }
    }

    function trackPointer(event: maplibregl.MapMouseEvent) {
        if (!map) return;
        const coordinate: Coordinate = [event.lngLat.lng, event.lngLat.lat];
        if (sketch) {
            if (event.point.dist(sketchEnd) < sketchStep) return;
            sketch.push(coordinate);
            sketchEnd = event.point;
            setSketch(sketch);
        } else if (press) {
            press.moved ||= event.point.dist(press.start) > sketchStep;
            if (!press.moved) return;
            const [from, to] = legEnds(press.hit.legEndId);
            insertDot.setLngLat(coordinate);
            setSketch([from, coordinate, to]);
        } else {
            const onMap = event.originalEvent.target === map.getCanvas();
            hover = onMap && !dragging && !draggingPin && !drawing && !picking ? lineHit(event.point) : null;
            overStop = dragging || draggingPin ? null : stopAt(event);
            overOverlay = overlayLayer?.hover(onMap && !hover && !overStop && !dragging && !draggingPin && !drawing && !picking ? event : undefined) ?? false;
        }
    }

    function releaseMap(event: maplibregl.MapMouseEvent) {
        if (event.originalEvent.target !== map?.getCanvas()) { cancelGesture(); return; }
        if (sketch && drawing) {
            const drawn = sketch;
            sketch = null;
            consumedPress = true;
            setSketch([]);
            if (drawn.length > 1 && drawn.every(([lng, lat]) => place({ lng, lat }))) onDrawn?.(drawing, drawn);
        } else if (press) {
            // A press without a drag stays a click, which opens the leg callout.
            const { hit, moved } = press;
            press = null;
            if (!moved) return;
            consumedPress = true;
            hover = null;
            setSketch([]);
            const at = place(event.lngLat);
            if (at) onInsert?.(hit.legEndId, at);
        }
    }

    function cancelGesture() {
        if (!press && !sketch) return;
        press = null;
        sketch = null;
        hover = null;
        consumedPress = true;
        setSketch([]);
    }

    onMount(() => {
        appliedTheme = theme;
        useMapProtocols();
        const terrainLease = terrain.acquire(maplibregl);
        // The relief and the contour lines show when the basemap is complete (`syncTerrainAndOverlays`).
        relief = terrainLease.relief();
        insertDot = new maplibregl.Marker({ element: Object.assign(document.createElement("div"), { className: "planner-insert-dot" }) });
        hoverDot = new maplibregl.Marker({ element: Object.assign(document.createElement("div"), { className: "planner-hover-dot" }) });
        try {
            // `zoomLevelsToOverscale` must stay `undefined`: its default splits the tiles of each vector source past the deepest
            // zoom of the source, and keeps only the source layers that a style layer draws. The route details read a source
            // layer that no style layer draws.
            map = new maplibregl.Map({ container, center, zoom, maxBounds: config.bounds, style: mapStyle(theme, styleConfig, relief), attributionControl: false, maxPitch: 0, renderWorldCopies: false, zoomLevelsToOverscale: undefined });
            // The script of the tile pictures moves the map.
            if (import.meta.env.DEV) Object.assign(window, { plannerMap: map });
            // The callout fits clear of the controls column and the bottom strip.
            calloutPopup = mapCallout(map, popupContent, { offset: calloutOffset,
                // A callout that the bar over the bottom would cut takes the room of that bar, but for the part of it that stays.
                free: whole => ({ left: 16, top: 16, right: container.clientWidth - controlsWidth, bottom: container.clientHeight - (whole ? Math.max(strip, bottomKept + 12) : bottomClear) }) });
            overlayLayer = new RouteOverlays(map, config.overlays, (message, retry = false) => { overlayStatus = message; overlayRetry = retry; }, hint => routeHint = hint);
            growBounds();
            fitInitialRoute();
            // A control at the bottom goes first in its corner: the scale bar stands left of the key of the credits.
            map.addControl(new ClosedAttribution(), "bottom-left");
            map.addControl(new maplibregl.ScaleControl({ maxWidth: 90, unit: "metric" }), "bottom-left");
            container.querySelector(".maplibregl-ctrl-attrib-button")?.append(markerIcon(ICON_PATHS.info));
            map.dragRotate.disable();
            map.touchZoomRotate.disableRotation();
            map.on("style.load", () => { ready = true; installTowns(); installRoute(); syncTerrainAndOverlays(); syncDataLayer(); });
            map.once("load", () => { basemapComplete = true; syncTerrainAndOverlays(); });
            map.setMissingStyleImageResolver((id) => {
                const icon = mapIcon(id);
                if (icon && !map!.hasImage(id)) map!.addImage(id, icon.image, { pixelRatio: icon.pixelRatio });
            });
            map.once("load", reportView);
            const terrainError = terrainRetry(map);
            map.on("error", (event) => {
                if ('name' in event.error && event.error.name === "AbortError") return;
                if (terrainError(event)) {
                    console.warn("Planner terrain:", event.error);
                    return;
                }
                // Data layers are decoration too, and each shows its own error. Their sources are named by the layer id.
                const source = (event as { sourceId?: string }).sourceId;
                if (source && dataLayer?.layers.some(layer => source === layer.id || source.startsWith(`${layer.id}-`))) {
                    console.warn("Planner data layer:", event.error);
                    return;
                }
                failure = "Some map data could not load. Check your connection, then retry.";
                errorDetail = event.error.message;
                console.error("Planner map:", event.error);
                // MapLibre does not repaint after a failed request, so the first load would wait for a camera move.
                // A failed tile also marks its source loaded, so an earlier repaint would fire load too soon.
                if (!basemapComplete && map!.areTilesLoaded()) map!.triggerRepaint();
            });
            map.on("click", (event) => {
                const target = event.originalEvent.target;
                if (consumedPress || drawing || (target instanceof Node && popupContent?.contains(target))) return;
                const at = place(event.lngLat);
                if (onPick) { if (at) onPick(at, [event.originalEvent.clientX, event.originalEvent.clientY]); return; }
                const stop = stopAt(event);
                if (stop) { onStopOpen?.(stop); return; }
                const hit = pickMode ? null : lineHit(event.point);
                const overlay = pickMode ? null : overlayLayer?.hit(event);
                overlaySelection = null;
                placeList = null;
                if (overlay?.kind === 'access') overlaySelection = overlay;
                else if (hit && quiet(hit.day)) onDayClick?.(hit.day);
                else if (hit) onLegClick?.(hit.legEndId, hit.coordinate);
                else onEmptyClick?.(at);
            });
            // MapLibre makes its canvas focusable, and the arrow keys pan it.
            map.getCanvas().addEventListener("keydown", (event) => {
                const at = map && place(map.getCenter());
                if (event.key !== "Enter" || !onPick || !at) return;
                const box = container.getBoundingClientRect();
                onPick(at, [box.left + box.width / 2, box.top + box.height / 2]);
            });
            map.on('contextmenu', inspectOverlay);
            map.on('touchstart', () => consumedPress = false);
            map.on('touchend', event => {
                // A long press must not also add a point through a synthetic click.
                if (consumedPress) event.originalEvent.preventDefault();
            });
            map.on("mousedown", pressMap);
            map.on("mousemove", trackPointer);
            map.on("mouseup", releaseMap);
            map.on("mouseout", () => {
                if (!press) hover = null; overOverlay = false; overStop = null; overlayLayer?.hover();
            });
            map.on("movestart", (event) => { onMoveStart?.(); if (event.originalEvent) { wholeRoute = false; onRiderMove?.(); } overOverlay = false; overlayLayer?.hover(); });
            map.on("moveend", reportView);
            map.on("zoomend", () => settledZoom = map!.getZoom());
            map.on("zoom", drawTowns);
            map.on("zoom", () => onZoom?.(map!.getZoom()));
            onZoom?.(map.getZoom());
            map.on("moveend", drawTowns);
            map.on("idle", () => loading = false);
            map.on("dataloading", () => loading = true);
            map.on("movestart", () => loading = true);
            map.on("zoom", () => {
                if (!placeList || placeList.level === level()) return;
                if (popupContent.contains(document.activeElement)) closeList();
                else placeList = null;
            });
        } catch (error) {
            failure = "The map could not start. This view needs a browser with WebGL enabled.";
            errorDetail = error instanceof Error ? error.message : String(error);
        }
        map?.on("dragstart",()=>dragging=true);
        map?.on("dragend",()=>dragging=false);
        let refit: ReturnType<typeof setTimeout> | undefined;
        const observer = new ResizeObserver(() => {
            map?.resize();
            growBounds();
            clearTimeout(refit);
            refit = setTimeout(() => {
                if (wholeRoute) fitRoute();
                calloutPopup?.refit(true);
            }, 150);
        });
        observer.observe(container);
        const preventDrag = (event: DragEvent) => event.preventDefault();
        container.addEventListener('dragstart', preventDrag);
        return () => {
            container.removeEventListener('dragstart', preventDrag);
            observer.disconnect();
            clearTimeout(refit);
            cancelAnimationFrame(drawFrame);
            pins.forEach(({ marker }) => marker.remove());
            townNames.forEach(marker => marker.remove());
            insertDot.remove();
            hoverDot.remove();
            calloutPopup?.remove();
            overlayLayer?.destroy();
            map?.remove();
            terrainLease.release();
        };
    });

    $effect(() => {
        if (!map || !ready || appliedTheme === theme) return;
        appliedTheme = theme;
        ready = false;
        // The new style shows the line as it is: a drawing stops, and the line that comes back is not new.
        cancelAnimationFrame(drawFrame);
        drawFrame = 0;
        waited = false;
        map.setStyle(mapStyle(theme, styleConfig, relief));
    });
    $effect(() => {
        coordinates;
        if (map && ready) {
            fitInitialRoute();
            // After a drag, an undo or an open the new line takes the place of the earlier one.
            showLine(untrack(() => waited && draw && !draggingPin) && !still());
            waited = untrack(() => routing);
            reportView();
        }
    });
    // While the router works the shown line goes pale, and a line that the router began drawing is shown whole. The line
    // that comes takes its full colour as fast as it went pale. After the effect of the line: a router that stops with no
    // line, as on a failure, leaves no wait behind.
    $effect(() => {
        waited = routing;
        if (!map || !ready || !map.getLayer("trip-line")) return;
        if (routing && drawFrame) untrack(() => showLine(false));
        for (const [id, full] of TRIP_LINES) {
            map.setPaintProperty(id, "line-opacity-transition", { duration: speed.tint });
            map.setPaintProperty(id, "line-opacity", routing ? full * .3 : full);
        }
    });
    const lastDay = $derived(segments.at(-1)?.day ?? 0);
    // A week step changes the looks of a few days and sends no line to the map.
    $effect(() => {
        const shown = Array.from({ length: lastDay }, (_, i) => dayLook(week, lit, i + 1));
        if (!map || !ready) return;
        if (shown.every(look => look === "colour")) {
            if (looks.size) map.removeFeatureState({ source: "trip" });
            looks.clear();
            return;
        }
        shown.forEach((look, i) => {
            if ((looks.get(i + 1) ?? "colour") === look) return;
            looks.set(i + 1, look);
            map!.setFeatureState({ source: "trip", id: i + 1 }, { look });
        });
    });
    $effect(() => { void [towns, litStop]; if (ready) untrack(drawTowns); });
    $effect(() => { const stop = overStop; untrack(() => onStopHover?.(stop)); });
    $effect(() => { contours; if (ready) syncTerrain(); });
    $effect(() => { const options = { ...mapOverlays }; const mode = accessMode; if (ready) { overlaySelection = null; overOverlay = false; overlayLayer?.set(options, mode); } });
    $effect(() => { void showRoute; if (ready) syncRouteVisibility(); });
    function syncDataLayer() {
        if (!map || !dataLayer) return;
        const { layers, shown, date } = dataLayer;
        // The hidden layers first, so a hidden layer never undoes what the shown one set on shared base layers.
        for (const layer of layers) if (layer !== shown) layer.sync(map, { shown: false, date, theme });
        shown?.sync(map, { shown: true, date, theme });
    }
    $effect(() => { void [dataLayer?.shown, dataLayer?.date, dataLayer?.shown?.variable?.value]; if (ready) untrack(syncDataLayer); });
    const slope = new SlopeAngle();
    // `ready` runs it again after a change of the theme, which loads a new style without the layer.
    $effect(() => { const shown = slopeAngle; if (map && ready) slope.sync(map, shown); });
    $effect(() => {
        const shown = wayLayer && { layer: wayLayer, hiking: accessMode === "walking", theme };
        if (map && ready && config.layers.ways) syncWays(map, config.layers.ways, shown);
    });
    const notes: maplibregl.Marker[] = [];
    $effect(() => {
        const list = showRoute ? dataLayer?.notes ?? [] : [];
        if (!map) return;
        for (const marker of notes.splice(0)) marker.remove();
        for (const { coordinate, text } of list) {
            const element = Object.assign(document.createElement('div'), { className: 'planner-map-note', textContent: text });
            notes.push(new maplibregl.Marker({ element, anchor: 'left', offset: [16, 0] }).setLngLat(coordinate).addTo(map));
        }
    });
    $effect(() => { const routing = routingPackage; if (ready) overlayLayer?.verify(routing); });
    $effect(() => {
        const data = restData();
        if (map && ready) (map.getSource("trip-rest") as GeoJSONSource | undefined)?.setData(data);
    });
    $effect(() => {
        highlightedLines;
        if (map && ready) (map.getSource("trip-highlight") as GeoJSONSource | undefined)?.setData(highlightData());
    });
    // A hit belongs to the line it was found on: a new line clears the place until the pointer moves again.
    $effect(() => {
        const hit = hover;
        untrack(() => onRouteHover?.(hit && coordinates.length > 1 ? nearestProgress(coordinates, hit.coordinate) : null));
    });
    $effect(() => {
        void coordinates;
        untrack(() => onRouteHover?.(null));
    });
    $effect(() => {
        if (picking) hover = null;
    });
    $effect(() => {
        if (!map) return;
        if (hoverProgress === null || !coordinates.length) { hoverDot.remove(); return; }
        hoverDot.setLngLat(coordinateAt(coordinates, hoverProgress));
        // `addTo` removes and inserts the element again, so it runs only when the dot is absent.
        if (!hoverDot.getElement().isConnected) hoverDot.addTo(map);
    });
    $effect(() => {
        if (!map) return;
        if (hover && !quiet(hover.day)) insertDot.setLngLat(hover.coordinate).addTo(map);
        else insertDot.remove();
    });
    $effect(() => {
        if (!map) return;
        if (drawing) {
            map.dragPan.disable();
            hover = null;
            return;
        }
        map.dragPan.enable();
        sketch = null;
        setSketch([]);
    });
    $effect(() => {
        if (map) map.getCanvas().style.cursor = dragging || draggingPin ? "grabbing" : drawing || picking ? "crosshair" : hover || overOverlay || overStop ? "pointer" : "grab";
    });

    function markerIcon(path: string) {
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

    const visitIcon = "M6 21V3m0 1c4-3 8 3 12 0v9c-4 3-8-3-12 0";
    // The start plays and the finish waves a chequered flag, as in the iPhone planner. A loop has only its start.
    const endpointIcons = {
        start: '<path d="M9 6.5v11l9-5.5z" fill="currentColor" />',
        finish: '<path d="M6 21V4h13v9H6" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round" />'
            + '<path d="M6 4h4.3v4.5H6zm8.7 0H19v4.5h-4.3zm-4.4 4.5h4.4V13h-4.4z" fill="currentColor" />',
    };

    function routeProgress(marker: maplibregl.Marker) {
        const at = marker.getLngLat();
        return nearestProgress(coordinates, [at.lng, at.lat]);
    }

    // The route points have pins only while the route shows.
    const pinPoints = $derived(points.filter((point) => showRoute || point.kind === "place" || point.kind === "marker"));
    // A place that a shown pin stands for, such as a visit, has no mark, so no group counts it.
    const pinnedPlaces = $derived(pinPoints.filter(point => point.id === selectedId || pinLook(week, point) !== "hidden")
        .flatMap(point => point.placeId ?? (point.kind === "place" ? [point.id] : [])));

    $effect(() => {
        if (!map || !action || !callout) return;
        const element = document.createElement("div");
        element.className = `planner-map-pin ${action} action-preview`;
        element.setAttribute("aria-hidden", "true");
        if (action === "waypoint") element.append(markerIcon(visitIcon));
        if (action === "night") element.append(markerIcon(placeCategories.camp.icon));
        const marker = new maplibregl.Marker({ element }).setLngLat(callout).addTo(map);
        return () => marker.remove();
    });

    // Keep unchanged marker elements mounted through searches and day selection.
    $effect(() => {
        if (!map || draggingPin) return;
        const shown = pinPoints;
        const ids = new Set(shown.map(point => point.id));
        for (const [id, pin] of pins) if (!ids.has(id)) { pin.marker.remove(); pins.delete(id); }
        let nightNumber = 0;
        for (const point of shown) {
            if (point.kind === "night") nightNumber++;
            const key = JSON.stringify([point, point.kind === 'night' ? nightNumber : 0]);
            if (pins.get(point.id)?.key === key) continue;
            pins.get(point.id)?.marker.remove();
            const dayEnd = point.kind === "dayend";
            const draggable = dayEnd ? !!onDayEndDrag : !!onPointMove && !point.fixed && point.kind !== "place";
            const button = document.createElement("button");
            button.type = 'button';
            button.draggable = false;
            button.className = `planner-map-pin ${point.kind} ${point.appearance ?? ""}${point.stop ? " lone" : ""}${point.named ? " named" : ""}${draggable ? " draggable" : ""}`;
            if (point.color) button.style.setProperty("--pin-color", point.color);
            button.setAttribute("aria-label", point.kind === "start" ? `Start: ${point.label}` : point.kind === "finish" ? `Finish: ${point.label}` : point.label);
            const title = dayEnd ? `${point.appearance === "moved" ? "Day end you moved" : "Day end suggested"} · drag along the route` : point.label + (draggable ? " · drag to move" : "");
            if ((point.kind === "place" || point.kind === "night") && point.category) {
                button.append(markerIcon(placeCategories[point.category].icon));
            } else if (point.kind === "waypoint") {
                button.append(markerIcon(visitIcon));
            } else if (point.kind === "start" || point.kind === "finish") {
                button.innerHTML = `<svg viewBox="0 0 24 24" aria-hidden="true" draggable="false">${endpointIcons[point.kind]}</svg>`;
            } else {
                button.textContent = point.markerLabel ?? (point.kind === "night" ? String(nightNumber) : "");
            }
            if (point.stop) button.dataset.stop = point.stop;
            if (point.stop || point.named) button.append(Object.assign(document.createElement("span"), { textContent: point.label }));
            button.addEventListener("click", (event) => {
                event.stopPropagation();
                overlaySelection = null;
                placeList = null;
                if (!onPick) return onPointSelect?.(point.id);
                const box = button.getBoundingClientRect();
                onPick(point.coordinate, [box.left + box.width / 2, box.top + box.height / 2]);
            });
            button.addEventListener('mouseenter', () => onPointHover?.(point.id));
            button.addEventListener('mouseleave', () => onPointHover?.(null));
            button.addEventListener('focus', () => onPointHover?.(point.id));
            button.addEventListener('blur', () => onPointHover?.(null));
            const marker = new maplibregl.Marker({ element: button, draggable }).setLngLat(point.coordinate).addTo(map);
            // Day ends stay last in the DOM, so a place added later at the same spot does not cover the drag handle.
            if (!dayEnd) map.getCanvasContainer().querySelector(".planner-map-pin.dayend")?.before(button);
            marker.on("dragstart", () => { draggingPin = true; hover = null; });
            if (dayEnd) {
                marker.on("drag", () => marker.setLngLat(coordinateAt(coordinates, routeProgress(marker))));
                marker.on("dragend", () => { onDayEndDrag?.(point.night!, routeProgress(marker)); draggingPin = false; });
            } else {
                // Outside the region the preview ends, and a drop there puts the pin back.
                marker.on("drag", () => onPointPreview?.(point.id, place(marker.getLngLat())));
                marker.on("dragend", () => {
                    const at = place(marker.getLngLat());
                    if (at) onPointMove?.(point.id, at);
                    else { marker.setLngLat(point.coordinate); onPointPreview?.(point.id, null); }
                    draggingPin = false;
                });
            }
            pins.set(point.id, { marker, button, key, point, draggable, title });
        }
        madePins = [...pins.values()];
    });
    $effect(() => {
        const view = map;
        if (!view || draggingPin || onPick) return;
        void settledZoom;
        const groups = dayGroups(madePins.map(pin => pin.point), at => view.project(at), week, selectedId, activeNight);
        const markers = groups.map(({ x, y, members, label, nights, offset }) => {
            const buttons = members.map(p => pins.get(p.id)!.button);
            for (const button of buttons) button.classList.add("grouped");
            const key = document.createElement("button");
            key.type = "button";
            key.className = "planner-day-group";
            key.textContent = label;
            key.title = `Show day ends ${nights.join(", ")}`;
            key.setAttribute("aria-label", key.title);
            const holder = document.createElement("div");
            holder.append(key);
            const marker = new maplibregl.Marker({ element: holder, offset: [0, offset] }).setLngLat(view.unproject([x, y])).addTo(view);
            key.onclick = event => {
                event.stopPropagation();
                const region = members.map(p => p.coordinate);
                if (view.getZoom() < view.getMaxZoom() - .1
                    && region.some(([lng, lat]) => lng !== region[0][0] || lat !== region[0][1])) {
                    wholeRoute = false;
                    fitBounds(region, view.getMaxZoom(), motionDuration(), true, 28);
                } else {
                    // Coincident nights cannot be separated by zooming.
                    const choices = members.map(point => {
                        const choice = document.createElement("button");
                        choice.type = "button";
                        choice.className = "planner-day-group";
                        choice.textContent = String(point.night);
                        choice.setAttribute("aria-label", `Day ${point.night}: ${point.label}`);
                        choice.onclick = event => { event.stopPropagation(); onPointSelect?.(point.id); };
                        return choice;
                    });
                    holder.replaceChildren(...choices);
                    choices[0].focus({ preventScroll: true });
                }
            };
            return () => { marker.remove(); for (const button of buttons) button.classList.remove("grouped"); };
        });
        return () => markers.forEach(remove => remove());
    });
    $effect(() => {
        for (const { point, marker, button, draggable, title } of madePins) {
            // The selected pin stays shown, so its callout never points at a hidden pin.
            const { id } = point, look = id === selectedId ? "shown" : pinLook(week, point);
            button.classList.toggle("selected", id === selectedId);
            button.classList.toggle('highlighted', id === hoveredId || (!!point.stop && point.stop === litStop));
            // A selected place of the highlighted kind stays amber, as its mark was.
            button.classList.toggle("matched", highlightedPlaceIds.includes(id) || (!!highlightedKind && point.kind === "place" && point.category === highlightedKind));
            button.setAttribute("aria-pressed", String(id === selectedId));
            button.classList.toggle("dot", look === "dot");
            button.classList.toggle("off", look === "hidden");
            marker.setDraggable(draggable && look === "shown");
            button.title = look === "dot" ? point.label : title;
        }
    });
    $effect(() => {
        void [bottomClear, bottomKept];
        untrack(() => {
            if (wholeRoute) fitRoute();
            calloutPopup?.refit(true);
        });
    });
    $effect(() => {
        const at = calloutAt;
        if (map) untrack(() => calloutPopup?.show(at));
    });

    // In the capture phase, so that Escape closes the route details or the place list before the page goes back a level.
    function escape(event: KeyboardEvent) {
        if (event.key !== 'Escape') return;
        cancelGesture();
        if (!overlaySelection && !placeList) return;
        event.preventDefault();
        overlaySelection = null;
        if (placeList) closeList();
    }
</script>

<svelte:window onmouseup={(event) => { if (event.target !== map?.getCanvas()) cancelGesture(); }}
    onblur={cancelGesture} onkeydowncapture={escape} />

<div class="map-frame" data-map-theme={theme} bind:clientWidth={frameWidth} bind:clientHeight={frameHeight}>
    <div class="map-canvas" bind:this={container} aria-label="Route map" aria-busy={loading && !failure}></div>
    {#if map}
        <PlaceMarks {map} {ready} {theme} url={config.places} kinds={placeKinds} highlight={highlightedKind} pinned={pinnedPlaces} still={!!drawing || !!onPick} onOpen={openMark} />
    {/if}
    <div class="popup-storage"><div bind:this={popupContent}>
        {#if placeList}
            <PlaceList places={placeList.places} onClose={closeList} onPick={(place) => { placeList = null; onPlaceClick?.(asPlace(place)); }} />
        {:else if overlaySelection}
            <MapOverlayDetails selection={overlaySelection} {theme} onclose={() => overlaySelection = null} />
        {:else if popup}{@render popup()}{/if}
    </div></div>
    {#if routeHint && !overlaySelection}
        <!-- The note starts from the pointer, or from the edge of the free area when the pointer is beyond it. -->
        {@const right = frameWidth - controlsWidth}
        {@const x = Math.min(routeHint.point.x, right)}
        {@const y = Math.min(routeHint.point.y, frameHeight - bottomClear)}
        {@const left = x > right / 2}
        <!-- The note opens on the side of the pointer with more room, and is never wider than that room. It keeps clear of the controls and the bottom strip. -->
        <div class="planner-map-note route-hint" style:left={`${x}px`} style:top={`${y}px`} style:max-width={`${(left ? x : right - x) - 22}px`}
            style:translate={`${left ? 'calc(-100% - 14px)' : '14px'} ${y > frameHeight - bottomClear - 44 ? 'calc(-100% - 12px)' : '18px'}`}>
            {#if routeHint.name}<b>{routeHint.name}</b>{/if}<span>Right-click for details</span>
        </div>
    {/if}
    {#if overlayStatus && !failure}
        <div class="overlay-status" role="status" style:bottom={statusBottom}>{overlayStatus}{#if overlayRetry}<button onclick={() => overlayLayer?.retry()}>Retry</button>{/if}</div>
    {/if}
    {#if !ready && !failure}<div class="map-status" role="status" style:bottom={statusBottom}>Loading map…</div>{/if}
    {#if failure}
        <div class="map-status" role="status" style:bottom={statusBottom}>
            {failure} <button onclick={() => { failure = ""; errorDetail = ""; map?.setStyle(map!.getStyle()); }}>Retry map</button>
            {#if errorDetail}<details><summary>Error details</summary>{errorDetail}</details>{/if}
        </div>
    {/if}
</div>

<style>
    /* No stacking context of its own, so a callout of the map can stand over the notes of the planner. */
    .map-frame { position: relative; min-height: 240px; height: 100%; background: var(--parchment); }
    .map-canvas { user-select: none; -webkit-user-select: none; width: 100%; height: 100%; min-height: 240px; }
    .popup-storage { display: none; }
    .overlay-status { position: absolute; left: 12px; max-width: calc(100% - 80px); padding: 6px 10px; border: 1.5px solid var(--ink); border-radius: var(--radius-frame); color: var(--ink); background: var(--panel); font-size: 13px; }
    .overlay-status button { margin-left: 8px; padding: 0; border: 0; background: none; color: inherit; font: inherit; font-weight: 700; text-decoration: underline; text-underline-offset: 3px; cursor: pointer; }
    .map-status { position: absolute; left: 12px; right: 12px; padding: 10px 12px; border: 1.5px solid var(--ink); border-radius: var(--radius-frame); background: var(--panel); color: var(--ink); font-size: 13px; }
    .map-status button { color: inherit; background: transparent; border: 0; text-decoration: underline; cursor: pointer; font: inherit; }
    /* The pins of the route. A shaping point, a stop and a night take the colour of their day. */
    :global(.planner-map-pin) { width: 28px; height: 28px; display: grid; place-items: center; box-sizing: border-box; padding: 0; border: 2px solid var(--panel); border-radius: 50%; background: var(--rust); color: var(--panel); font: 700 13px var(--sans); cursor: pointer; transition: box-shadow var(--tint) var(--arrive); }
    :global(.planner-map-pin.action-preview) { pointer-events: none; }
    :global(.planner-map-pin.draggable) { cursor: grab; }
    :global(.planner-map-pin:is(.start, .finish)) { color: var(--ink); background: var(--key); border: 1.5px solid var(--ink); }
    :global(.planner-map-pin.finish) { border-radius: 7px; }
    :global(.planner-map-pin:is(.start, .finish) svg) { width: 16px; height: 16px; }
    :global(.planner-map-pin.via) { width: 20px; height: 20px; background: var(--pin-color, var(--route)); }
    :global(.planner-map-pin.pass) { width: 22px; height: 22px; background: var(--panel); border: 3px solid var(--pin-color, var(--route)); }
    :global(.planner-map-pin.marker) { width: 24px; height: 24px; background: var(--parchment-2); border: 1.5px solid var(--ink); color: var(--ink); }
    :global(.planner-map-pin.marker:empty)::after { content: ""; width: 6px; height: 6px; border-radius: 50%; background: currentColor; }
    /* The pin of a point of the kind `place`, such as the place of the open callout: a disc, white with an ink outline,
       and amber when its kind is highlighted. A place with a pin has no mark of `PlaceMarks`. */
    :global(.planner-map-pin.place) { width: 26px; height: 26px; border: 1px solid var(--ink); color: var(--ink); background: var(--key); }
    :global(.planner-map-pin.place svg) { width: 15px; height: 15px; }
    :global(.planner-map-pin svg) { width: 21px; height: 21px; }
    :global(.planner-map-pin.waypoint) { background: var(--ink-soft); }
    :global(.planner-map-pin.suggested) { color: var(--ink-soft); background: var(--parchment-2); border: 2px dashed var(--ink-soft); }
    :global(.planner-map-pin.night:not(.suggested)) { color: var(--panel); background: var(--pin-color, var(--ink-soft)); }
    :global(.planner-map-pin.dayend) { width: 24px; height: 24px; font: 600 11px var(--sans); color: var(--pin-color); background: var(--panel); border: 2px dashed var(--pin-color); }
    :global(.planner-map-pin.dayend.moved) { border-style: dotted; }
    :global(.planner-map-pin.dayend.moved)::after { content: ""; position: absolute; bottom: 2px; width: 3px; height: 3px; border-radius: 50%; background: currentColor; }
    :global(.planner-map-pin.dayend.draggable) { cursor: ew-resize; }
    /* Outside the week a night mark is a small dot, and a shaping point is hidden. */
    :global(.planner-map-pin.dot:is(.night, .dayend)) { width: 10px; height: 10px; border: 2px solid color-mix(in srgb, var(--ink-faint) 70%, var(--panel)); background: var(--panel); font-size: 0; cursor: pointer; }
    :global(.planner-map-pin.dot > *), :global(.planner-map-pin.dot)::after { display: none; }
    :global(.planner-day-group) {
        background: var(--panel); color: var(--ink); font: 700 12px var(--sans); cursor: pointer;
        border: 1.5px solid var(--ink); border-radius: 14px; height: 26px; padding: 0 7px;
    }
    :global(.planner-day-group:hover) { background: var(--amber); color: var(--on-amber); }
    :global(.planner-map-pin.grouped), :global(.planner-map-pin.off) { display: none; }
    /* A lone place of a night is a small mark with its name in the style of a map label. */
    :global(.planner-map-pin.lone) { width: 18px; height: 18px; border: 1px solid var(--ink); }
    :global(.planner-map-pin.lone svg) { width: 11px; height: 11px; }
    :global(.planner-map-pin:is(.lone, .named) span) { position: absolute; left: 100%; margin-left: 2px; padding: 1px 6px; border-radius: var(--radius-frame); color: var(--ink); font: 500 12.5px var(--sans); white-space: nowrap; paint-order: stroke; -webkit-text-stroke: 3.5px color-mix(in srgb, var(--panel) 92%, transparent); }
    /* Highlighted: a place of the highlighted kind, a place of a stop under the pointer, and a named place are amber with
       an ink outline, as a highlighted mark; a lit name is a note with an ink outline. Nothing is black. */
    :global(.planner-map-pin:is(.place.matched, .named, .lone.highlighted)) { width: 30px; height: 30px; border: 1.5px solid var(--ink); background: var(--place-disc); color: var(--on-amber); }
    :global(.planner-map-pin.lone:is(.matched, .named, .highlighted)) { width: 22px; height: 22px; }
    :global(.planner-map-pin:is(.lone.highlighted, .named) span), :global(.planner-map-town.lit) { background: var(--panel); color: var(--ink); -webkit-text-stroke: 0; box-shadow: inset 0 0 0 1.5px var(--ink); }
    /* Selected: the pin of the open callout has 1.5 px more of ink around it, on any fill: a place gets a heavy outline,
       as a layer that is on has. A rim of the panel parts it from its neighbours. Under the pointer, that ink is faint. */
    :global(.planner-map-pin.selected) { box-shadow: 0 0 0 1.5px var(--ink), 0 0 0 3.5px var(--panel); }
    :global(.planner-map-pin.highlighted:not(.selected, .lone)) { box-shadow: 0 0 0 1.5px color-mix(in srgb, var(--ink) 35%, transparent); }
    /* The name of a town beside its area. The padding is that of the note of the lit name, so the name stays in place. */
    :global(.planner-map-town) { padding: 2px 9px; border-radius: var(--radius-frame); color: var(--ink); font: 700 14px var(--sans); white-space: nowrap; paint-order: stroke; -webkit-text-stroke: 4px color-mix(in srgb, var(--panel) 92%, transparent); cursor: pointer; }
    :global(.planner-map-town.left) { translate: -100%; }
    :global(.planner-map-town.open) { pointer-events: none; }
    :global(.planner-map-town em) { margin-left: 5px; color: var(--ink-soft); font: 500 12.5px var(--sans); }
    :global(.planner-map-pin:hover) { filter: brightness(1.08); }
    :global(.planner-map-pin:focus-visible) { outline: 2px solid var(--ink); outline-offset: 5px; }
    /* A note on the map, such as the value of a layer beside a night, has the outline of what floats. */
    :global(.planner-map-note) { padding: 1px 7px; border: 1.5px solid var(--ink); border-radius: var(--radius-frame); color: var(--ink); background: var(--panel); font: 600 12px/20px var(--sans); font-variant-numeric: tabular-nums; white-space: nowrap; pointer-events: none; }
    .route-hint { position: absolute; display: flex; align-items: center; gap: 8px; box-sizing: border-box; min-height: 32px; padding: 4px 11px; font-size: 14px; font-weight: 700; }
    .route-hint :is(b, span) { min-width: 0; overflow: hidden; text-overflow: ellipsis; }
    /* A long route name gives way before the gesture does. */
    .route-hint b { flex-shrink: 1000; font-weight: inherit; }
    .route-hint span { color: var(--ink-soft); font-weight: 400; }
    :global(.planner-hover-dot) { width: 12px; height: 12px; border: 3px solid var(--panel); border-radius: 50%; background: var(--ink); pointer-events: none; }
    :global(.planner-insert-dot) { width: 14px; height: 14px; border: 2.5px solid var(--route); border-radius: 50%; background: var(--panel); pointer-events: none; }
    /* The scale bar and the key of the credits, side by side at the bottom left. */
    .map-frame :global(.maplibregl-ctrl-bottom-left) { display: flex; align-items: center; gap: 14px; left: 14px; bottom: 10px; }
    .map-frame :global(.maplibregl-ctrl-bottom-left .maplibregl-ctrl) { float: none; margin: 0; }
    .map-frame :global(.maplibregl-ctrl-scale) { padding: 0 6px 3px; border: 2px solid var(--ink); border-top: 0; background: none; color: var(--ink); font: 700 13px/1.1 var(--mono); text-shadow: 0 0 3px var(--panel), 0 0 3px var(--panel); }
    .map-frame :global(.maplibregl-ctrl-attrib.maplibregl-compact) { position: relative; width: 28px; height: 28px; min-height: 0; padding: 0; border-radius: 50%; background: none; color: var(--ink-soft); }
    .map-frame :global(.maplibregl-ctrl-attrib .maplibregl-ctrl-attrib-button) { position: static; display: grid; place-items: center; box-sizing: border-box; width: 28px; height: 28px; border: 1px solid var(--line); border-radius: 50%; background: var(--key); color: var(--ink); transition: background-color var(--tint) var(--arrive); }
    .map-frame :global(.maplibregl-ctrl-attrib .maplibregl-ctrl-attrib-button:hover) { background: var(--key-over); }
    .map-frame :global(.maplibregl-ctrl-attrib.maplibregl-compact-show .maplibregl-ctrl-attrib-button) { background: var(--sunken); }
    .map-frame :global(.maplibregl-ctrl-attrib .maplibregl-ctrl-attrib-button:focus) { box-shadow: none; }
    .map-frame :global(.maplibregl-ctrl-attrib .maplibregl-ctrl-attrib-button:focus-visible) { outline: 2px solid var(--ink); outline-offset: 2px; }
    .map-frame :global(.maplibregl-ctrl-attrib-button svg) { width: 16px; height: 16px; }
    /* Open, the credits are a note beside their key. */
    .map-frame :global(.maplibregl-ctrl-attrib-inner) { position: absolute; left: 36px; bottom: 0; box-sizing: border-box; width: max-content; max-width: min(420px, calc(100vw - 210px)); max-height: calc(var(--map-height, 100vh) - 80px); overflow: auto; padding: 5px 10px; border: 1.5px solid var(--ink); border-radius: var(--radius-frame); background: var(--panel); font: 12px/1.4 var(--sans); }
    .map-frame :global(.maplibregl-ctrl-attrib a) { color: var(--ink-soft); text-decoration: underline; text-underline-offset: 2px; }
</style>
