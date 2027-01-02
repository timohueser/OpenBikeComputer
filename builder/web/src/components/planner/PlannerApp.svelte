<script lang="ts">
    import { onMount, tick, untrack } from 'svelte';
    import PlannerMap from './PlannerMap.svelte';
    import Icon from '../../lib/ui/Icon.svelte';
    import { speed } from '../../lib/ui/motion';
    import Profile from './PlannerProfile.svelte';
    import DrawerTitle from './DrawerTitle.svelte';
    import Query from './PlannerQuery.svelte';
    import Resize from './PanelResize.svelte';
    import TripBar from './TripBar.svelte';
    import RoutePreferences from './RoutePreferences.svelte';
    import SaveWindow, { type SaveAnswer, type SaveMode } from './SaveWindow.svelte';
    import Itinerary from './Itinerary.svelte';
    import TripStrip from './TripStrip.svelte';
    import TripRow from './TripRow.svelte';
    import RouteList from './RouteList.svelte';
    import QueryResults from './QueryResults.svelte';
    import MapCallout, { type CalloutKind, type EditableKind } from './MapCallout.svelte';
    import MapSettings from './MapSettings.svelte';
    import PlaceKinds from './PlaceKinds.svelte';
    import MapLegends, { type MapLegend } from './MapLegends.svelte';
    import LayerDateBar from './LayerDateBar.svelte';
    import LayerInspect from './LayerInspect.svelte';
    import LayerStrip from './LayerStrip.svelte';
    import TrailViewControl from './TrailViewControl.svelte';
    import TrailViewWindow from './TrailViewWindow.svelte';
    import type { Near } from '../../lib/planner/trailview-first';
    import { routeColours, routeNights } from '../../lib/planner/trailview-route';
    import { hasTrailView } from '../../lib/planner/trailview';
    import { dataLayers } from '../../lib/planner/layers/registry';
    import { SLOPE_ANGLE_ZOOM, slopeLegend } from '../../lib/planner/layers/slope-angle';
    import { WAYS_ZOOM, wayLegend, type WayLayer } from '../../lib/planner/way-layers';
    import { canRide, rideIndoors } from '../../lib/trailview/ride/indoor';
    import { fineTerrain } from '../../lib/trailview/stream/terrain';
    import { addDays, type DataLayer } from '../../lib/planner/layers/data-layer';
    import { networkShare, networkLegend, routeKindTitles, type OverlayOptions } from '../../lib/planner/route-overlays';
    import type { BikeType } from '../../lib/planner/riding-profiles';
    import type { RoutePlan, StageEnd } from '../../lib/planner/signed-route-plan';
    import type { CatalogRecord } from '../../lib/planner/signed-routes';
    import LibraryPanel from './PlanLibrary.svelte';
    import type { RouteListing } from '../../lib/library/records';
    import type { Library } from '../../lib/library/store';
    import { PlanSession } from '../../lib/planner/plan-session.svelte';
    import { router } from '../../lib/router.svelte';
    import { ROUTES } from '../../lib/routes';
    import {
        dayStage, joinDays, splitDay, addClickedPoint, addPointNear, knownStay, closeLoop, releaseNight, multiDay, hasEndpoints as endpointsChosen,
        insertPoint, maxRidingDays, partDays, nightOrderConflicts, dragPointOut,
        orderedRoutePoints, pinNight, pinNights, planView, daySegments, reorderPoint, replacePoint, startLoopHere, visitNumbers,
        setDrawnLeg, setLegMode, setSplit, setEndpoint, removeRoutePoint, endpointLabel, isWaypointLabel, waypointLabel,
        type Day, type LegMode, type Place, type PlaceRef, type RoutePoint, type Trip,
    } from '../../lib/planner/editor';
    import { coordinateAt, kmPerDegree, nearestProgress, routeSlice, type Coordinate } from '../../lib/planner/geo';
    import type { PlaceCategory } from '../../lib/planner/poi-kinds';
    import { placeChoice } from '../../lib/planner/place-choice.svelte';
    import { config } from '../../lib/planner/map-data';
    import { beforeReload } from '../../lib/planner/release';
    import { townName } from '../../lib/planner/point-names';
    import { dayColor } from '../../lib/planner/day-colors';
    import { dayEnds, nightTowns } from '../../lib/planner/day-names';
    import { profileSamples, sampleIndex } from '../../lib/planner/profile-data';
    import { StopFinder, stretchKey, type NightChoices, type NightPreview } from '../../lib/planner/night-stops.svelte';
    import { nightKinds, nightWindows, proposal, proposeNights, suitable, suits, withProposals, type Proposal, type Stop } from '../../lib/planner/stops';
    import { searchPlan } from '../../lib/planner/search/plan';
    import { ACTS, sameValue, stretchOf, type Slots } from '../../lib/planner/search/slots';
    import { containing, weekOf } from '../../lib/planner/week';
    import { placeDetails, withDetails, type QueryChange, type SearchPlace, type SearchState, type SearchContext, type Where } from '../../lib/planner/search/types';
    import { placeSource } from '../../lib/planner/place-index';
    import { asPlace, category, sleepCategory, stayKind } from '../../lib/planner/search/presentation';
    import { applyQueryChanges, placeChange, placeCheck } from '../../lib/planner/search/actions';
    import type { MapPoint, MapSegment, MapTown } from '../../lib/planner/map-types';
    import { appearance } from '../../lib/theme.svelte';
    import { routingKey, type RoutingLine, type Surface } from '../../lib/planner/routing';
    import { surfaceLines } from '../../lib/planner/surface-data';
    import { DRAWER_CLOSED, DRAWER_MIN, resizeDrawer } from '../../lib/planner/drawer';
    import { mainRoadStretches } from '../../lib/planner/main-roads';
    import { closureStretches } from '../../lib/planner/route-closures';
    import { alpineStretches } from '../../lib/planner/route-difficulty';
    import { legGaps, routeGaps } from '../../lib/planner/route-gaps';
    import { noteKey, routeNotes as notesOf, type RouteNote } from '../../lib/planner/route-notes';
    import RouteNotes from './RouteNotes.svelte';
    import { distanceIn } from '../../lib/settings/format';
    import { settings } from '../../lib/settings/settings.svelte';
    const defaultLabels: Record<EditableKind, string> = {
        via: 'Shaping point',
        pass: 'Pass here',
        waypoint: 'Visit',
        night: 'Overnight spot',
        marker: 'Marker',
    };

    // The page gives the library, so that the cover job hears the saves of the planner.
    // While `active` is false the planner is hidden under another page and reads no keys.
    let { library, active = true }: { library: Library; active?: boolean } = $props();
    const session = new PlanSession(opened);
    const trip = $derived(session.trip);
    const planId = $derived(session.plan.id);
    let fitPlan = $state(false);
    // The next line of the router draws itself on the map: after an edit, not after a drag, an undo or another plan.
    let drawNext = $state(false);
    let libraryOpen = $state(false);
    let picker: HTMLInputElement;
    const pickFiles = () => picker.click();
    let dropping = $state(false);
    const hasEndpoints = $derived(endpointsChosen(trip));
    const nextEndpoint = $derived(trip.points.some(p => p.kind === 'start') ? 'finish' : 'start');
    const shown = $derived(session.shown);
    // The line of the trip or of the drag preview. While a new line is calculated, only the shown line is an earlier one.
    const currentRoute = $derived(session.stale ? undefined : shown.line);
    const visualRoute = $derived(shown.line);
    // What the empty profile says about a route with a start and a finish.
    const routingStatus = $derived(session.routeError || 'Calculating route…');
    // The router works on the line of the trip: the bar under the title row runs.
    const calculating = $derived(hasEndpoints && !currentRoute && !session.routeError);
    $effect(() => {
        if (fitPlan && currentRoute && map) {
            const id = planId;
            fitPlan = false;
            void tick().then(() => { if (planId === id) map?.fitRoute(); });
        }
    });
    const distance = (km: number) => `${distanceIn(km * 1000).toFixed(1)} ${settings.units}`;
    // The surface row shows the unknown surface and the pushing; only what no other part shows stands here.
    const routingMessage = $derived(session.dragging ? session.previewStatus : currentRoute
        ? [currentRoute.unroutedKm && `${distance(currentRoute.unroutedKm)} manual / access unverified`, currentRoute.unknownElevationKm && 'elevation incomplete'].filter(Boolean).join(' · ')
        : '');
    // A rider move gives up automatic return for the whole search, even after another result moves the map.
    let searchView = $state<'restore' | 'keep' | null>(null);
    const searching = $derived(searchView !== null);
    let night = $state(1);
    let expandedDay = $state<number | null>(null);
    // The night that the rider chooses: its seam is open in the day list.
    let choosingNight = $state<number | null>(null);
    // A night that opened, until the map shows it.
    let nightToShow = $state<number | null>(null);
    let stopId = $state<string | null>(null);
    let litStop = $state<string | null>(null);
    const stopFinder = new StopFinder();
    let selectedId = $state<string | null>(null);
    // The point whose panel row lights up for a moment after it was added or pinned.
    let revealId = $state<string | null>(null);
    let revealTimer: ReturnType<typeof setTimeout> | undefined;
    // A spot picked on the map, and the point it replaces when a point becomes an overnight.
    let pending = $state<Coordinate | null>(null);
    let pendingSource = $state<string | null>(null);
    // What the next map click does instead of its usual action: end a day there, draw a leg, or open TrailView. A new
    // selection ends it.
    let mapMode = $state<{ kind: 'night' } | { kind: 'draw'; legEndId: string } | { kind: 'look'; touch: boolean } | null>(null);
    const picking = $derived(mapMode?.kind === 'night');
    const drawing = $derived(mapMode?.kind === 'draw' ? mapMode.legEndId : null);
    // Where an add or leg callout opened; a leg callout also names its leg.
    let placePreview = $state<PlaceCategory | null>(null);
    let spot = $state<{ coordinate: Coordinate; legEndId?: string } | null>(null);
    // The selected place when it is not a fixture: a basemap place.
    let mapPlace = $state<Place | null>(null);
    const theme = $derived<'light' | 'dark'>(appearance.dark ? 'dark' : 'light');
    let hoveredId = $state<string | null>(null);
    let contours = $state(true);
    let slopeAngle = $state(false);
    let wayLayer = $state<WayLayer | null>(null);
    let mapZoom = $state(0);
    let mapOverlays = $state<OverlayOptions>({ network: 'cycling', access: true });
    let showRoute = $state(true);
    // The map shows one data layer at a time; '' shows none.
    let shownLayerId = $state('');
    const dataLayer = $derived(dataLayers.find(layer => layer.id === shownLayerId));
    // The layer date follows the trip start until the rider picks another day; it never changes the trip.
    let layerDate = $state<string | null>(null);
    const today = new Date(Date.now() - new Date().getTimezoneOffset() * 60_000).toISOString().slice(0, 10);
    const shownDate = $derived(layerDate ?? trip.startDate ?? today);
    let searchState = $state<SearchState>({ loading: false, error: '', answer: null });
    let searchBox = $state<Query>();
    let searchRevision = $state(0);
    let searchViewRevision = $state(0);
    let viewBounds = $state<[number, number, number, number]>(config.bounds);
    // The steepness and the slope angle come from the heights. Where the middle of the map has no terrain of a national
    // model, their frames say so.
    const fine = fineTerrain(config);
    let coarse = $state(false);
    const heightsShown = $derived(slopeAngle || wayLayer === 'steepness');
    $effect(() => {
        // No note while the answer for this view is not known.
        coarse = false;
        if (!heightsShown) return;
        const [west, south, east, north] = viewBounds;
        let current = true;
        fine([(west + east) / 2, (south + north) / 2]).then(held => { if (current) coarse = !held; }, () => {});
        return () => { current = false; };
    });
    /** The end of the name of a frame: a layer draws from `zoom`, and one that comes from the heights names coarse terrain. */
    const legendNote = (zoom: number, heights: boolean) => mapZoom < zoom ? { zoomIn: () => map?.zoomBy(zoom - mapZoom) }
        : heights && coarse ? { note: 'coarse terrain here', hint: 'The heights here come from a 30 m model. Steep places can be wrong.' } : {};
    /** The legends of the layers that are on, from the top of their stack on the map. */
    const legends = $derived<MapLegend[]>([
        ...(wayLayer ? [{ ...wayLegend(wayLayer, trip.bike === 'hiking', theme), ...legendNote(WAYS_ZOOM, wayLayer === 'steepness') }] : []),
        ...(slopeAngle ? [{ label: 'Slope angle', legend: slopeLegend, ...legendNote(SLOPE_ANGLE_ZOOM, true) }] : []),
        ...(dataLayer ? [{ label: dataLayer.label, ...(dataLayer.error ? { text: dataLayer.error } : dataLayer.source ? { legend: dataLayer.legend(theme) } : { text: 'Loading…' }) }] : []),
    ]);
    const network = $derived(mapOverlays.network === 'none' ? null : { label: routeKindTitles[mapOverlays.network], legend: networkLegend(theme) });
    let legendsHeight = $state(0), networkHeight = $state(0);
    const legendBottom = $derived(network ? networkHeight + 18 : 46);
    let dateBarHeight = $state(0);
    let here = $state<{ coordinate: Coordinate; at: number } | undefined>();
    let applyingQuery = $state(false);
    let queryApplyError = $state('');
    /** What the last action on a place of the search changed, for the slots that listed the place, until the next edit,
     * and the way back to Explore and the shown week before it, which its "Undo" brings back. */
    let searchDone = $state.raw<{ text: string; slots: Slots; view: { exploreBack: unknown; weekStart: number; restedStart: number } } | null>(null);
    // A failure, a limit or a slow import that the rider should know of, until the next edit.
    let notice = $state('');
    // The open window of a save, a copy, a rename or the question before another route replaces the open one.
    let asking = $state<{ mode: SaveMode; answer: (answer: SaveAnswer) => void } | null>(null);
    let hoverProgress = $state<number | null>(null);
    // The place on the route under the map pointer, for the profile.
    let mapHover = $state<number | null>(null);
    // The surface that the rider points at in the surface legend, for the map. A legend that leaves the page lights nothing.
    let litSurface = $state<Surface>();
    $effect(() => { if (!visualRoute || !profileOpen) litSurface = undefined; });
    let sideWidth = $state(404);
    let profileHeight = $state(280);
    let profileOpen = $state(true);
    // The drawer without a profile opens only on request, so it keeps the rider's choice for the route.
    let emptyOpen = $state(false);
    let viewportHeight = $state(900);
    let viewportWidth = $state(1200);
    let mapHeight = $state(600);
    let map = $state<PlannerMap>();
    // The plan came from the Explore page; "Find another route" gives this state back to it.
    let exploreBack = $state.raw<unknown>(undefined);
    const bike = $derived<BikeType>(trip.bike ?? 'touring');
    const activityNetwork = $derived(bike === 'hiking' ? 'hiking' : bike === 'mtb' ? 'mtb' : 'cycling');
    /** A shown route network is the one of the activity; a network that is off stays off. */
    function showActivityNetwork() {
        if (mapOverlays.network !== 'none') mapOverlays = { ...mapOverlays, network: activityNetwork };
    }
    $effect(() => { void activityNetwork; untrack(showActivityNetwork); });

    const minProfile = $derived(viewportWidth <= 760 && dataLayer?.strip ? 320 : DRAWER_MIN);
    const maxProfile = $derived(Math.max(minProfile, Math.min(340, viewportHeight - 400)));
    const hasProfile = $derived(!!visualRoute);
    const drawerOpen = $derived(hasProfile ? profileOpen : emptyOpen);
    const drawerHeight = $derived(drawerOpen ? Math.min(Math.max(profileHeight, minProfile), maxProfile) : DRAWER_CLOSED);
    const maxSide = $derived(Math.max(320, Math.min(460, viewportWidth - 540)));
    function resizeProfile(value: number, byKey: boolean) {
        const next = resizeDrawer(drawerHeight, value, byKey);
        const open = next > DRAWER_CLOSED;
        if (hasProfile) profileOpen = open; else emptyOpen = open;
        if (open) profileHeight = next;
    }
    const multi = $derived(multiDay(trip));
    // The view follows the type on each path that changes it: the day count, Undo, Redo, a search, an import. An action
    // on a place of the search and its "Undo" keep the search, whose list the rider still chooses from.
    let viewMulti: boolean | undefined, keepSearch = false;
    $effect.pre(() => {
        if (viewMulti !== undefined && multi !== viewMulti) untrack(() => {
            night = 1;
            expandedDay = null;
            stopChoosing();
            if (!keepSearch) exitSearch();
            clearSelection();
        });
        viewMulti = multi;
    });
    // The days of the trip without its suggested nights. The towns are searched around their ends, and the suggestions
    // then move them. A drag preview changes the line but not the trip, so they follow the line of the trip.
    const evenDays = $derived(planView(trip, session.line).days);
    // The week in focus of a long trip, by its first day. It never reads the suggested nights. The week rests 300 ms after
    // its last move, or after the end of a drag on the strip; the night search reads only the rested week.
    let weekStart = $state(1);
    let restedStart = $state(1);
    let stripDragging = $state(false);
    const week = $derived(weekOf(evenDays.length, weekStart));
    // The map fits the week when it rests after a move of the strip or of ‹ ›. Any map move that starts before the rest,
    // by the rider or by the page, cancels the fit, and so does an opened day or night: the fit never undoes what the
    // rider chose. The fit clears the flag before it moves the map.
    let fitWeek = false;
    // The day that the pointer lights on the strip.
    let litDay = $state<number | null>(null);
    $effect(() => {
        const start = weekStart;
        if (stripDragging) return;
        const timer = setTimeout(() => {
            restedStart = start;
            if (!fitWeek) return;
            fitWeek = false;
            if (weekShown) map?.showWeek(routeSlice(coordinates, weekShown.from, weekShown.to));
        }, 300);
        return () => clearTimeout(timer);
    });
    function moveWeek(start: number) {
        weekStart = start;
        if (week && ((expandedDay !== null && (expandedDay < week.start || expandedDay > week.end))
            || (choosingNight !== null && !week.nights.includes(choosingNight)))) {
            expandedDay = null;
            stopChoosing();
            if (!searching) clearSelection();
        }
        fitWeek = true;
    }
    /** Moves the week the least that puts day `day` inside it. */
    function showInWeek(day: number | undefined) {
        fitWeek = false;
        if (week && day !== undefined) weekStart = containing(evenDays.length, week.start, day);
    }
    // The open night: the day list shows its seam in place of the other days. It stays while the route is recalculated.
    const seamNight = $derived(multi && !searching && choosingNight !== null && choosingNight < evenDays.length ? choosingNight : null);
    let itinerary = $state<Itinerary>();
    // Before the night changes the panel: the day list takes the places of its cards, which then glide from there.
    $effect.pre(() => { void seamNight; untrack(() => itinerary?.hold()); });
    // A night that the plan no longer has must not open again when a later change brings its day back. A route that is
    // still calculated keeps the night, so the page stays open while it is recalculated.
    $effect(() => {
        if (currentRoute && choosingNight !== null && choosingNight >= evenDays.length) untrack(stopChoosing);
    });
    // Towns are searched for every night still to choose, of the rested week on a long trip, so the day list can suggest a
    // place for each.
    const stopWindows = $derived(multi ? nightWindows(trip, session.line, seamNight, weekOf(evenDays.length, restedStart)?.nights) : {});
    const routeKey = $derived(routingKey(trip));
    $effect(() => {
        const stretches = Object.values(stopWindows), route = routeKey, context = searchContext;
        if (!session.dragging) untrack(() => stopFinder.want(route, context, stretches));
    });
    const nightStops = (night: number) => stopWindows[night] ? stopFinder.found[stretchKey(routeKey, stopWindows[night])] : undefined;
    const readyStops = (night: number): Stop[] => { const found = nightStops(night); return found?.state === 'ready' ? found.stops : []; };
    // The map shows a night once for each opening, so a change of its kinds does not move the map. A night with a window
    // waits while its towns load; a move of the rider or the close of the night drops the wait, so the map never jumps late.
    $effect(() => {
        const number = nightToShow;
        if (number === null || (number === seamNight && stopWindows[number] && (nightStops(number)?.state ?? 'loading') === 'loading')) return;
        nightToShow = null;
        if (number === seamNight) untrack(() => { const area = nightArea(number); if (area) map?.showNight(...area); });
    });
    const proposals = $derived(multi ? proposeNights(trip, session.line, readyStops) : new Map<number, Proposal>());
    const campsites = $derived([...proposals].flatMap(([night, { place }]) => place && stayKind(place.place.placeKind) === 'camp' ? [{ night, place: place.place }] : []));
    const planned = $derived(withProposals(shown.trip, shown.line, proposals));
    const view = $derived(planView(planned, shown.line));
    // Ascent and descent stay unknown while a part of the line has no elevation.
    const totals = $derived.by(() => {
        if (!visualRoute) return null;
        const known = visualRoute.unknownElevationKm === 0;
        return { ...view.summary, ascent: known ? view.summary.ascent : null, descent: known ? view.summary.descent : null };
    });
    const coordinates = $derived(view.coordinates);
    const total = $derived(view.total);
    // The route list follows the points of the trip, also while their new line is calculated.
    const stops = $derived(session.stale ? planView(trip, undefined).stops : view.stops);
    const visualStops = $derived(view.stops);
    // A suggested night is not a day end the rider moved.
    const days = $derived(view.days.map(day => day.split && trip.splits?.[day.number] === undefined ? { ...day, split: false } : day));
    // The stretch of the week on the shown line, with the suggested nights.
    let preview = $state.raw<NightPreview | null>(null);
    const nightView = $derived(preview?.night === seamNight && preview.days.length === days.length ? preview : null);
    const displayDays = $derived(nightView?.days ?? days);
    const weekShown = $derived(week && { ...week, from: displayDays[week.start - 1]?.from ?? 0, to: displayDays[week.end - 1]?.to ?? 1 });
    const focusedDay = $derived(multi && !searching ? days.find(d => d.number === expandedDay) ?? null : null);
    const itineraryShown = $derived(multi && !!visualRoute && (!!currentRoute || calculating));
    const queryPlan = $derived(searchPlan(trip, view));
    // The slots of the search. The stretch of "Where" is the part of the route that the profile selects and the map
    // shows, as route progress; a stretch of the whole route is none.
    let searchSlots = $state.raw<Slots>({});
    const endpoint = $derived(searching && !searchState.loading && !searchState.error ? searchState.answer?.endpoint : undefined);
    const searchRing = $derived.by<Coordinate[]>(() => {
        if (!endpoint) return [];
        const { coordinate: [lon, lat], radius } = endpoint;
        const dy = radius / kmPerDegree, dx = dy / Math.cos(lat * Math.PI / 180);
        return Array.from({ length: 64 }, (_, i) => [lon + dx * Math.cos(i * Math.PI / 32), lat + dy * Math.sin(i * Math.PI / 32)]);
    });
    const part = $derived.by<[number, number] | null>(() => {
        const stretch = stretchOf(searchSlots.where, queryPlan, !!searchSlots.find && 'fact' in searchSlots.find)
            ?? (!searchState.loading && searchSlots.where?.part && searchState.answer?.range);
        return stretch && total && (stretch[0] > 0 || stretch[1] < total) ? [stretch[0] / total, stretch[1] / total] : null;
    });
    // The map fits the part when the rider changes the area, not when the route changes under it.
    let fitted: Where | undefined;
    $effect(() => {
        const where = searchSlots.where, ring = searchRing, selected = part;
        untrack(() => {
            if (!where) fitted = undefined;
            if (sameValue(where, fitted) || (!ring.length && !selected)) return;
            fitted = where;
            map?.fitCoordinates(ring.length ? ring : routeSlice(coordinates, selected![0], selected![1]), true);
        });
    });
    // The rider moves, so a position older than five minutes is left out and the search asks for a new one.
    // A getter, because time passing changes no dependency of the context.
    const searchContext = $derived<SearchContext>({ view: viewBounds, get here() { return here && Date.now() - here.at < 300_000 ? here.coordinate : undefined; },
        startDate: trip.startDate, plan: queryPlan });
    const conflicts = $derived(multi ? nightOrderConflicts(shown.trip, shown.line) : []);
    const gaps = $derived(visualRoute ? routeGaps(visualStops, coordinates) : []);
    const gapLegs = $derived(visualRoute ? legGaps(visualStops, coordinates, visualRoute.gapLegs) : []);
    const routeNotes = $derived(notesOf(gaps, gapLegs, closureStretches(visualRoute), alpineStretches(visualRoute), mainRoadStretches(visualRoute, shown.trip.bike)));
    // Plan edits rebuild the notes without a new route, so the shown note is kept by key; a route without it marks nothing.
    let shownKey = $state<string | null>(null);
    let previewNote = $state.raw<RouteNote>();
    const shownNote = $derived(routeNotes.find(note => noteKey(note) === shownKey));
    function showNote(note: RouteNote) {
        shownKey = note === shownNote ? null : noteKey(note);
        if (shownKey) map?.fitCoordinates(note.coordinates.flat());
    }
    const highlighted = $derived(litSurface ? surfaceLines(visualRoute, litSurface) : (previewNote ?? shownNote)?.coordinates ?? []);
    const openStop = $derived(seamNight !== null ? readyStops(seamNight).find(stop => stop.id === stopId && suits(stop, nightKinds(trip, seamNight))) : undefined);
    const nights: NightChoices = {
        get choosing() { return seamNight; },
        get stopId() { return openStop?.id ?? null; },
        get shownId() { return selectedId; },
        get lit() { return litStop; },
        light: id => litStop = id,
        found: nightStops,
        window: night => stopWindows[night] ?? null,
        kinds: night => nightKinds(trip, night),
        setKinds: (night, kinds) => {
            if (calloutKind === 'stay') clearSelection();
            const { [night]: _, ...others } = trip.nightStay ?? {}, stay = knownStay(trip.stay);
            const same = !kinds || (kinds.length === stay.length && kinds.every(kind => stay.includes(kind)));
            commit({ ...trip, nightStay: same ? others : { ...others, [night]: kinds } });
        },
        release: night => { commit(releaseNight(trip, night)); stopChoosing(); },
        join: night => { commit(joinDays(trip, night)); stopChoosing(); },
        around: night => {
            if (proposals.has(night)) return proposals.get(night);
            const end = days[night - 1].to * total, kinds = nightKinds(trip, night);
            const stop = readyStops(night).filter(stop => suits(stop, kinds) && Math.abs(stop.km - end) <= 3).sort((a, b) => Math.abs(a.km - end) - Math.abs(b.km - end))[0];
            return stop && proposal(stop, kinds, end);
        },
        get campsites() { return campsites.length; },
        keepCampsites: () => keepCampsites(),
        // The chosen night is the one a place callout and a map pick end. Its seam takes the place of an open day.
        choose: number => {
            choosingNight = nightToShow = number;
            stopId = litStop = null;
            clearSelection();
            if (number !== null) { showRoute = true; night = number; expandedDay = null; }
        },
        open: id => {
            stopId = id;
            litStop = null;
            clearSelection();
            if (!openStop || seamNight === null) return;
            const places = suitable(openStop, nights.kinds(seamNight));
            if (places.length === 1) selectedId = places[0].place.id;
            map?.showStop(places.map(p => p.place.coordinate));
        },
        endHere: (night, stop) => endDayIn(night, stop),
        stay: (night, place) => stayAt(night, place),
        selectPlace: place => { clearSelection(); selectedId = place?.id ?? null; },
        pick: () => pickOnMap(),
        retry: night => { const window = stopWindows[night]; if (window) stopFinder.retry(stretchKey(routeKey, window)); },
    };
    // Where each day starts and ends, as the day list names it, for the rail of the profile.
    const keptTowns = new Map<number, string>();
    const dayRoute = $derived(dayEnds(planned, days.length, nightTowns(days, nights, keptTowns).map((town, i) => nightView?.night === i + 1 ? nightView.town : town)));
    // One stretch per leg and day, so the map can tell legs apart and colour days.
    // Point actions only borrow the map. A stop permits a turnaround, so its line can differ from Shape.
    let probe = $state.raw<{ kind: EditableKind; night?: number } | null>(null);
    let probeView = $state.raw<ReturnType<typeof planView> | null>(null);
    $effect(() => {
        probeView = null;
        if (!probe || !spot || selectedId !== 'add' || !showRoute || !currentRoute || gaps.length || probe.kind === 'marker') return;
        const { kind, night } = probe, { coordinate } = spot;
        if (kind === 'night' && !night) return;
        const draft = kind === 'night' ? pinNight(trip, currentRoute, night!, coordinate, '')
            : addClickedPoint(trip, currentRoute, { id: 'preview', label: '', coordinate, kind });
        const controller = new AbortController();
        const timer = setTimeout(() => {
            session.calculate(draft, controller.signal).then(line => {
                if (!controller.signal.aborted && !line.gapLegs.length) probeView = planView(draft, line);
            }).catch(() => { /* Keep the saved line if the preview is unavailable. */ });
        }, 300);
        return () => { clearTimeout(timer); controller.abort(); };
    });
    const segments = $derived<MapSegment[]>(daySegments(probeView ?? { ...view, days: displayDays }).map(segment => ({ ...segment, color: dayColor(segment.day, theme) })));
    const results = $derived((searchState.answer?.results ?? []).map(result => ({ place: asPlace(result) })));
    // The map shows the stops of the open night as the list does: a town as an area and a lone place as a pin. The open stop
    // is alone on the map, with a pin for each of its places.
    const seamStops = $derived(seamNight === null ? [] : (openStop ? [openStop] : readyStops(seamNight))
        .map(stop => ({ id: stop.id, name: stop.name, places: suitable(stop, nights.kinds(seamNight)).map(p => p.place) })));
    const towns = $derived<MapTown[]>(seamStops.filter(stop => stop.places.length > 1)
        .map(({ id, name, places }) => ({ id, name, places: places.map(place => place.coordinate), open: !!openStop })));
    const visiblePlaces = $derived(searching ? results.map(result => result.place) : seamStops.filter(stop => openStop || stop.places.length === 1).flatMap(stop => stop.places));
    const selectedPoint = $derived(trip.points.find(p => p.id === selectedId));
    const shownPlace = $derived((mapPlace?.id === selectedId ? mapPlace : undefined) ?? visiblePlaces.find(p => p.id === selectedId));
    // List searches leave out details such as the website and phone; they load per place id, and null means search has none.
    let details = $state.raw<Record<string, SearchPlace | null>>({});
    let detailsError = $state('');
    const detailsId = $derived(shownPlace?.id ?? selectedPoint?.placeId);
    $effect(() => {
        // A new selection of the same place makes a new `mapPlace`, so a failed request runs again.
        const id = detailsId;
        void mapPlace;
        detailsError = '';
        if (!id || !placeSource(id) || untrack(() => id in details)) return;
        const coordinate = untrack(() => (shownPlace ?? selectedPoint)!.coordinate);
        const abort = new AbortController();
        placeDetails(id, coordinate, abort.signal).then(found => {
            if (!abort.signal.aborted) details = { ...details, [id]: found ?? null };
        }).catch(() => { if (!abort.signal.aborted) detailsError = 'Place details are unavailable. Try selecting the place again.'; });
        return () => abort.abort();
    });
    const selectedPlace = $derived(shownPlace && withDetails(shownPlace, details[shownPlace.id]));
    // A stop made from a mapped place shows that place, by its kind until its details arrive.
    const pointPlace = $derived.by(() => {
        const point = selectedPoint;
        return point?.placeId && point.placeKind ? withDetails({ ...point, id: point.placeId, kind: 'place', category: category(point.placeKind), description: '' },
            details[point.placeId]) : undefined;
    });
    const previewCoordinate = $derived(selectedId === 'pending' ? pending : selectedPlace?.coordinate ?? null);
    // The riding day of each route point, by its place on the line.
    const pointDays = $derived.by(() => {
        const length = visualStops.at(-1)?.distance || 1;
        return new Map(visualStops.map(stop => [stop.point.id, days.find(day => stop.distance / length <= day.to)?.number]));
    });
    const mapPoints = $derived.by(() => {
        // A shaping point of the way back lies on a stop of the way out: the map draws the stop only.
        const stops = trip.points.filter(p => p.kind !== 'via' && p.kind !== 'marker');
        const covered = (p: RoutePoint) => p.kind === 'via' && stops.some(stop => stop.coordinate[0] === p.coordinate[0] && stop.coordinate[1] === p.coordinate[1]);
        const numbers = visitNumbers(orderedRoutePoints(trip), multi);
        const pins: MapPoint[] = trip.points.filter(p => !covered(p) && !(probeView && probe?.kind === 'night' && p.night === probe.night)).map(p => ({
            ...p,
            day: pointDays.get(p.id),
            kind: !multi && p.kind === 'night' ? 'waypoint' : p.kind,
            // A point that shapes the line has the colour of its day on the line.
            color: multi && p.kind === 'night' ? dayColor(p.night!, theme) : p.kind === 'via' || p.kind === 'pass' ? dayColor(pointDays.get(p.id) ?? 1, theme) : undefined,
            markerLabel: multi && p.kind === 'night' ? String(p.night) : numbers.get(p.id)?.toString(),
            // A night at a place to sleep shows its kind instead of its number.
            category: multi && p.kind === 'night' ? sleepCategory(p.placeKind) : undefined,
            fixed: p.kind === 'night',
        }));
        const places = [...new Map([...visiblePlaces, ...(selectedPlace ? [selectedPlace] : [])].map(place => [place.id, place])).values()];
        const lone = new Map(openStop ? [] : seamStops.flatMap(stop => stop.places.length === 1 ? [[stop.places[0].id, stop.id] as const] : []));
        for (const p of places) {
            if (p.id === selectedId || !pins.some(pin => pin.coordinate[0] === p.coordinate[0] && pin.coordinate[1] === p.coordinate[1])) pins.push({ ...p, stop: lone.get(p.id), named: p.id === nightView?.placeId || undefined, appearance: openStop && !searching ? 'option' : undefined });
        }
        if (pending) pins.push({ id: 'pending', coordinate: pending, label: 'Overnight spot', kind: 'place', appearance: 'suggested' });
        // Day ends come last, so they stay on top of a candidate place at the same spot and can be dragged.
        for (const day of multi && visualRoute ? (probeView?.days ?? displayDays).slice(0, -1) : []) {
            if (day.pinned || (day.number === nightView?.night && nightView.placeId) || trip.points.some(point => point.kind === 'night' && point.night === day.number)) continue;
            pins.push({
                id: `dayend-${day.number}`, kind: 'dayend', night: day.number, coordinate: coordinateAt(probeView?.coordinates ?? coordinates, day.to),
                label: `Day ${day.number} ends here for now`, markerLabel: String(day.number), color: dayColor(day.number, theme),
                appearance: day.split ? 'moved' : undefined,
            });
        }
        return pins;
    });
    const calloutKind = $derived<CalloutKind | null>(
        selectedId === 'add' || selectedId === 'leg' ? selectedId
        : selectedId?.startsWith('dayend-') ? 'dayend'
        : selectedPoint ? 'point'
        : selectedPlace && openStop && !mapPlace ? 'stay'
        : selectedPlace || selectedId === 'pending' ? 'place'
        : null,
    );
    const calloutCoordinate = $derived.by(() => {
        if (calloutKind === 'add' || calloutKind === 'leg') return spot?.coordinate ?? null;
        if (calloutKind === 'place' || calloutKind === 'stay') return previewCoordinate;
        if (!showRoute && selectedPoint?.kind !== 'marker') return null;
        return mapPoints.find(p => p.id === selectedId)?.coordinate ?? null;
    });
    const legMode = $derived(trip.points.find(p => p.id === spot?.legEndId)?.leg ?? 'routed');

    let lineSamples = $state.raw<{ layer: DataLayer; line: RoutingLine; samples: unknown } | null>(null);
    $effect(() => {
        const layer = dataLayer, line = visualRoute;
        if (!layer || !line || untrack(() => lineSamples?.layer === layer && lineSamples.line === line)) return;
        const abort = new AbortController();
        layer.sample(line, abort.signal).then(samples => { if (!abort.signal.aborted) lineSamples = { layer, line, samples }; }, () => {});
        return () => abort.abort();
    });
    const routeSamples = $derived(dataLayer && visualRoute && lineSamples?.layer === dataLayer && lineSamples.line === visualRoute ? lineSamples.samples : null);
    const layerYear = $derived(dataLayer?.year?.(routeSamples, { date: shownDate, theme }));
    const dateHeight = $derived(dataLayer && layerYear ? dateBarHeight : 0);
    // Keep the controls column and the calendar above the date bar inside the map.
    const mapMin = $derived(Math.max(368, dateHeight + legendBottom + 280));
    // The night after day n falls n − 1 days after the layer date.
    const layerNotes = $derived.by(() => {
        if (!multi || !dataLayer?.nights || !routeSamples || !visualRoute) return [];
        const points = profileSamples(visualRoute);
        const ends = days.slice(0, -1);
        const stops = ends.map(day => ({ index: Math.min(points.length - 1, sampleIndex(points, day.to)), date: addDays(shownDate, day.number - 1) }));
        return dataLayer.nights(routeSamples, stops).flatMap((text, i) => text ? [{ coordinate: coordinateAt(coordinates, ends[i].to), text }] : []);
    });
    // A map click with a layer shown adds the years at that spot to the callout.
    let pinSamples = $state.raw<{ layer: DataLayer; at: Coordinate; samples: unknown } | null>(null);
    $effect(() => {
        const layer = dataLayer, at = calloutKind === 'add' ? spot?.coordinate : undefined;
        if (!layer || !at) return;
        const abort = new AbortController();
        layer.sample({ coordinates: [at], elevation: [null] }, abort.signal).then(samples => { if (!abort.signal.aborted) pinSamples = { layer, at, samples }; }, () => {});
        return () => abort.abort();
    });
    const pinChart = $derived(dataLayer && calloutKind === 'add' && pinSamples?.layer === dataLayer && pinSamples.at === spot?.coordinate ? dataLayer.chart(pinSamples.samples, 0, { date: shownDate, theme }) : null);

    // A query runs again when anything it sends other than the map view changes.
    $effect(() => { void [queryPlan, here, trip.startDate]; untrack(() => searchRevision++); });

    onMount(() => {
        void session.start(library);
        beforeReload(() => session.saved());
        return () => session.close();
    });

    /** Resets the view after another plan replaced the trip. */
    function opened() {
        exploreBack = undefined;
        clearSelection();
        exitSearch();
        showRoute = true;
        drawNext = false;
        night = 1;
        expandedDay = null;
        stopChoosing();
        hoverProgress = null;
        searchBox?.reset();
        restedStart = weekStart = 1;
        fitWeek = false;
        fitPlan = true;
        nameVisits(session.trip);
    }

    function nameVisits(trip: Trip) {
        trip.points.filter(point => point.autoLabel).forEach(point => { void session.nameVisit(point); void nameEndpoint(point); });
    }

    /** Commits `next`, and names the points whose automatic label it reset. */
    function commitNamed(next: Trip) {
        const labels = new Map(trip.points.map(p => [p.id, p.label]));
        commit(next);
        nameVisits({ ...next, points: next.points.filter(p => labels.get(p.id) !== p.label) });
    }

    /** Names a start or finish that still has its placeholder after the nearest place in the tiles that the map has loaded,
     * else after the nearest town in the basemap tiles around it. A found name stays: the two lookups can disagree, so a
     * second lookup could rename the point by itself. */
    async function nameEndpoint(point: RoutePoint) {
        if (!point.autoLabel || (point.kind !== 'start' && point.kind !== 'finish') || point.label !== endpointLabel(point.kind)) return;
        const label = map?.placeName(point.coordinate) ?? await townName(point.coordinate);
        if (label) session.autoName(point.id, point.coordinate, label);
    }

    $effect(() => {
        if (!active) libraryOpen = false;
        if (!libraryOpen) session.closeList();
    });

    async function openLibrary() {
        libraryOpen = true;
        await session.listPlans();
    }

    // `#/planner/ID` opens plan ID, and `#/planner/new` a new plan, at `history.state.place` when a page gives one. The
    // address then drops the id, so Back does not open it again.
    $effect(() => {
        const id = router.route === 'planner' ? router.id : undefined;
        if (!id || !session.ready) return;
        router.replace(ROUTES.planner);
        if (id === 'new') untrack(() => {
            const signed = history.state?.signed as { route: CatalogRecord; plan: RoutePlan; ends?: StageEnd[]; back: unknown } | undefined;
            if (!signed) return void newPlan().then(() => showStart(history.state?.place));
            // The entry keeps no route, so the planner never plans it twice.
            history.replaceState({ ...history.state, signed: undefined }, '');
            void planSignedRoute(signed.route, signed.plan, signed.back, signed.ends);
        });
        // The open plan keeps its Undo history and its map view.
        else if (id !== untrack(() => session.plan.id)) untrack(() => void openPlan(id));
    });

    /** A box of some size fits the map; a point shows at the zoom of a place. */
    function showStart(place: { lon: number; lat: number; box?: [number, number, number, number] } | undefined) {
        if (!place) return;
        const [west, south, east, north] = place.box ?? [place.lon, place.lat, place.lon, place.lat];
        if (west < east && south < north) map?.fitCoordinates([[west, south], [east, north]]);
        else map?.showPlace([place.lon, place.lat], 12);
    }

    function ask(mode: SaveMode): Promise<SaveAnswer> {
        return new Promise(answer => asking = { mode, answer });
    }

    /** Asks before another route replaces a route with changes: "Save" saves it, "Discard" deletes its draft, which
     * would open with the route again. A new route with no points has nothing to save. False at "Cancel" or a failed
     * save. */
    async function leave(): Promise<boolean> {
        // A save that fails makes the route changed again.
        await session.whenSaved();
        if (!session.changed) return true;
        const answer = session.canSave ? await ask('leave') : false;
        if (answer === false) {
            await session.discard();
            return true;
        }
        // An edit or an Undo during the save leaves the route changed, so it asks again.
        return answer !== null && await session.save(answer) && leave();
    }

    async function save() {
        const name = session.stored ? '' : await ask('save');
        return typeof name === 'string' && await session.save(name);
    }

    async function saveCopy() {
        const name = await ask('copy');
        if (!name || !await session.saveCopy(name)) return;
        // The trip bar of the copy is a new one.
        await focusMore();
    }

    async function renameRoute() {
        const name = await ask('rename');
        if (name) await session.rename(session.plan, name);
    }

    async function discard() {
        if (!await session.discard()) return;
        afterHistory();
    }

    async function openPlan(id: string) {
        if (!await leave()) return;
        if (!await session.open(id)) {
            if (session.libraryError) notice = session.libraryError;
            return;
        }
        libraryOpen = false;
    }

    async function importFiles(files: File[]) {
        // GPX files ask at the choice of their line.
        if (!files.some(file => /\.gpx$/i.test(file.name)) && !await leave()) return;
        if (!libraryOpen) await openLibrary();
        await session.importFiles(files);
    }

    async function duplicate(plan: RouteListing) {
        if (await leave()) await session.duplicate(plan);
    }

    async function importGpx(roads: boolean) {
        if (!await leave()) return;
        if (roads) notice = 'Planning on roads…';
        const failed = await session.importGpx(roads, coordinate => map?.placeName(coordinate));
        notice = failed?.length === 1 ? `${failed[0]} could not be planned on roads, so it keeps the file's line`
            : failed?.length ? `${failed.length} files could not be planned on roads, so they keep the file's line` : '';
        if (failed) libraryOpen = false;
    }

    function dragOver(event: DragEvent) {
        if (!event.dataTransfer?.types.includes('Files')) return;
        event.preventDefault();
        dropping = true;
    }

    function drop(event: DragEvent) {
        event.preventDefault();
        dropping = false;
        const files = [...event.dataTransfer?.files ?? []];
        if (files.length) void importFiles(files);
    }

    function commit(next: Trip) {
        session.commit(next);
        drawNext = true;
        afterEdit();
    }

    function afterEdit() {
        if (!hasEndpoints) { expandedDay = null; hoverProgress = null; }
        notice = '';
        searchDone = null;
    }

    function edit(change: Partial<Trip>) {
        commit({ ...trip, ...change });
    }

    /** Clears the selection and keeps the map mode: a search answer can arrive while the rider draws or picks. */
    function deselect() {
        hoveredId = null;
        selectedId = null;
        mapPlace = null;
        pending = null;
        pendingSource = null;
        spot = null;
        probe = null;
    }

    function clearSelection() {
        deselect();
        mapMode = null;
    }

    /** Keeps the day the rider works on after the number of days changed. */
    function clampNight() {
        night = Math.max(1, Math.min(night, planView(trip, session.line).days.length));
        if (expandedDay !== null) expandedDay = night;
    }

    function afterHistory() {
        drawNext = false;
        clearSelection();
        clampNight();
        notice = '';
        searchDone = null;
        nameVisits(trip);
    }

    /** Opens the day a point lies in and lights its row for a moment. */
    function reveal(id: string, day: number | null) {
        showRoute = true;
        if (day !== null && multi) {
            showInWeek(day);
            night = day;
            expandedDay = day;
            stopChoosing();
            exitSearch();
        }
        revealId = id;
        clearTimeout(revealTimer);
        revealTimer = setTimeout(() => revealId = null, speed.flash);
    }

    function dayOf(coordinate: Coordinate): number | null {
        const at = nearestProgress(coordinates, coordinate);
        return (days.find(d => at <= d.to) ?? days.at(-1))?.number ?? null;
    }

    function undo() {
        if (session.undo()) afterHistory();
    }

    function redo() {
        if (session.redo()) afterHistory();
    }

    function exitSearch() {
        if (!searching) return;
        searchView = null;
        searchDone = null;
        searchBox?.reset();
    }

    function clearSearch() {
        if (!searching) return;
        const restore = searchView === 'restore';
        searchView = null;
        searchDone = null;
        if (restore && multi && expandedDay !== null) showDay(expandedDay);
        else {
            clearSelection();
            if (restore) map?.fitRoute();
        }
    }

    /** Opens a day and fits its route on the map. */
    function showDay(number: number) {
        showRoute = true;
        showInWeek(number);
        night = number;
        expandedDay = number;
        stopChoosing();
        exitSearch();
        clearSelection();
        const day = days[number - 1];
        map?.fitCoordinates(routeSlice(coordinates, Math.max(0, day.from - .04), Math.min(1, day.to + .04)));
    }

    /** Opens a night in the day list. */
    function openNight(number: number) {
        fitWeek = false;
        // The night before the week stands at the left edge of the profile: it is one of the week's nights already.
        if (!week?.nights.includes(number)) showInWeek(number);
        exitSearch();
        nights.choose(number);
    }

    function showAllDays() {
        showRoute = true;
        expandedDay = null;
        stopChoosing();
        clearSelection();
        map?.fitRoute();
    }

    function showDayEnd(day: Day) {
        if (day.pinned) inspectPoint(day.pinned);
        else if (day.number === days.length) inspectPoint(orderedRoutePoints(trip).at(-1)!);
        else showNightArea(day.number);
    }

    function selectPlace(place: Place) {
        choosePlace(place);
        map?.showPlace(place.coordinate, 12);
    }

    /** Opens a mapped place without changing the search area. */
    function choosePlace(place: Place) {
        clearSelection();
        mapPlace = { ...place };
        selectedId = place.id;
    }

    function selectPoint(id: string) {
        if (id === 'pending') return;
        const place = visiblePlaces.find(p => p.id === id) ?? (mapPlace?.id === id ? mapPlace : undefined);
        if (place) {
            const stop = seamStops.find(stop => stop.places.some(p => p.id === id));
            if (!stop) choosePlace(place);
            else if (openStop) nights.selectPlace(place);
            else nights.open(stop.id);
            return;
        }
        clearSelection();
        selectedId = id;
        const number = id.startsWith('dayend-') ? Number(id.slice('dayend-'.length)) : trip.points.find(p => p.id === id)?.night;
        if (number && multi) {
            showInWeek(number);
            night = number;
            expandedDay = number;
            stopChoosing();
            exitSearch();
        }
    }

    function inspectPoint(point: RoutePoint) {
        if (point.kind !== 'marker') showRoute = true;
        selectPoint(point.id);
        map?.showPlace(point.coordinate, 12);
    }

    function pickOnMap() {
        clearSelection();
        mapMode = { kind: 'night' };
    }

    // Outside the region (null), a click only clears the selection.
    function emptyClick(coordinate: Coordinate | null) {
        if (!coordinate) {
            if (!picking && selectedId) clearSelection();
        } else if (picking) {
            mapMode = null;
            pending = coordinate;
            selectedId = 'pending';
        } else if (selectedId) {
            clearSelection();
        } else {
            spot = { coordinate };
            selectedId = 'add';
        }
    }

    function addHere(kind: EditableKind) {
        const coordinate = spot!.coordinate;
        if (kind !== 'night') {
            addPoint(coordinate, kind);
            return;
        }
        clearSelection();
        pending = coordinate;
        selectedId = 'pending';
    }

    function legClick(legEndId: string, coordinate: Coordinate) {
        clearSelection();
        spot = { coordinate, legEndId };
        selectedId = 'leg';
    }

    function setLeg(mode: LegMode) {
        const legEndId = spot!.legEndId!;
        if (mode === 'drawn') {
            clearSelection();
            mapMode = { kind: 'draw', legEndId };
            return;
        }
        commit(setLegMode(trip, legEndId, mode));
    }

    async function planSignedRoute(route: CatalogRecord, plan: RoutePlan, explore?: unknown, ends?: StageEnd[]) {
        if (!await leave()) return;
        if (!await session.planSignedRoute(route, plan, coordinate => map?.placeName(coordinate), ends)) {
            notice = `${route.name ?? route.ref} could not be planned. ${session.libraryError}`;
            return;
        }
        exploreBack = explore;
        map?.fitCoordinates(plan.points);
    }

    function closeToStart() {
        clearSelection();
        commit(closeLoop(trip));
    }

    function insert(legEndId: string, coordinate: Coordinate, dragged = false) {
        clearSelection();
        commit((dragged ? dragPointOut : insertPoint)(trip, legEndId, coordinate));
        drawNext = !dragged;
    }

    function drawn(legEndId: string, line: Coordinate[]) {
        mapMode = null;
        commit(setDrawnLeg(trip, legEndId, line));
    }

    // A day end dropped within 2 km of a town with somewhere to sleep moves to that town.
    function moveDayEnd(number: number, progress: number) {
        const km = progress * total;
        const kinds = nightKinds(trip, number);
        const town = readyStops(number).filter(stop => suits(stop, kinds) && Math.abs(stop.km - km) <= 2).sort((a, b) => Math.abs(a.km - km) - Math.abs(b.km - km))[0];
        commit(setSplit(trip, session.line, number, town && total ? proposal(town, kinds, km).km / total : progress));
    }

    // A kept night moves to the town and stays kept.
    function endDayIn(number: number, stop: Stop) {
        if (!total) return;
        const end = proposal(stop, nightKinds(trip, number));
        const next = days[number - 1].pinned
            ? pinNight(trip, session.line, number, coordinateAt(coordinates, end.km / total), stop.name, undefined, {})
            : setSplit(trip, session.line, number, end.km / total);
        commit(next);
        stopChoosing();
        reveal(`night-${number}`, null);
    }

    function reorder(id: string, offset: number) {
        const next = reorderPoint(trip, id, offset);
        if (next !== trip) commitNamed(next);
    }

    function keepCampsites() {
        const camps = campsites.map(({ night, place }) => ({ night, coordinate: place.coordinate, label: place.label, place: placeRef(place) }));
        const next = pinNights(trip, session.line, camps);
        if (next !== trip) commit(next);
    }

    function splitDayAt(day: Day) {
        if (evenDays.length >= maxRidingDays) notice = `${maxRidingDays} days is the most a trip can have`;
        else commit(splitDay(trip, session.line, day));
    }

    function stopChoosing() {
        if (calloutKind === 'stay') clearSelection();
        choosingNight = nightToShow = null;
        stopId = litStop = null;
    }

    function stayAt(sleepDay: number, place: Place) {
        // A place already on the route as a stop becomes the night, not a second point beside it.
        const source = trip.points.find(p => p.kind !== 'night' && p.coordinate[0] === place.coordinate[0] && p.coordinate[1] === place.coordinate[1]);
        const next = pinNight(trip, session.line, sleepDay, place.coordinate, place.label, source?.id, placeRef(place));
        if (next === trip) return;
        commit(next);
        stopChoosing();
        clearSelection();
        reveal(`night-${sleepDay}`, null);
    }

    /** Where the rider sleeps on night `number`: the planned end of its day, at its pinned or suggested place if it has one.
     * Then the places of the towns listed for the night, nearest that end first. */
    function nightArea(number: number): [Coordinate, Coordinate[][]] | undefined {
        if (!total) return;
        const { pinned, to } = days[number - 1], place = pinned ? undefined : nights.around(number)?.place, km = to * total;
        const kinds = nights.kinds(number), towns = readyStops(number).filter(stop => suits(stop, kinds)).sort((a, b) => Math.abs(a.km - km) - Math.abs(b.km - km));
        return [pinned?.coordinate ?? place?.place.coordinate ?? coordinateAt(coordinates, to), towns.map(stop => suitable(stop, kinds).map(p => p.place.coordinate))];
    }

    /** Fits the map to the end of the day of night `number` and its three nearest towns, or, with no towns to show, to
     * the stretch of route searched for them. */
    function showNightArea(number: number) {
        const area = nightArea(number), window = stopWindows[number];
        if (!area) return;
        showRoute = true;
        const towns = area[1].slice(0, 3).flat();
        map?.fitCoordinates(towns.length || !window ? [area[0], ...towns]
            : routeSlice(coordinates, Math.max(0, window[0] / total - .02), Math.min(1, window[1] / total + .02)));
    }

    function stayHere(sleepDay: number) {
        if (!previewCoordinate) return;
        const coordinate: Coordinate = [...previewCoordinate];
        const source = trip.points.find(p => p.id === pendingSource);
        const label = selectedPlace?.label ?? (source && !['via', 'pass'].includes(source.kind) ? source.label : 'Overnight spot');
        const current = trip;
        const place = selectedPlace ? placeRef(selectedPlace) : { placeKind: source?.placeKind, placeId: source?.placeId };
        const next = pinNight(current, session.line, sleepDay, coordinate, label, pendingSource ?? undefined, place);
        if (next === current) return;
        commit(next);
        clearSelection();
        reveal(`night-${sleepDay}`, sleepDay);
    }

    const placeRef = (place: Place): PlaceRef => ({ placeKind: place.placeKind, placeId: place.id, locality: place.locality });

    function newPoint(coordinate: Coordinate, kind: EditableKind, label?: string): RoutePoint {
        // A visit's name is the planner's, even a mapped place's: it follows the point until the rider renames it.
        const autoLabel = kind === 'waypoint';
        return { id: crypto.randomUUID(), coordinate: [...coordinate], label: label ?? (autoLabel ? waypointLabel(trip.points) : defaultLabels[kind]),
            autoLabel: autoLabel || undefined, kind };
    }

    function addPoint(coordinate: Coordinate, kind: EditableKind) {
        const point = newPoint(coordinate, kind);
        commit(addClickedPoint(trip, session.line, point));
        clearSelection();
        if (kind === 'via') showRoute = true;
        else reveal(point.id, dayOf(point.coordinate));
        void session.nameVisit(point);
    }

    /** Closes the place card and shows the changed part of the route: from the point before the new stop to the point
     * after it. The stop stays lit until the pointer lights another one or the next click. */
    function addVisit(place: Place) {
        const point = { ...newPoint(place.coordinate, 'waypoint', place.label), ...placeRef(place) };
        commit(addPointNear(trip, session.line, point));
        clearSelection();
        hoveredId = point.id;
        reveal(point.id, dayOf(point.coordinate));
        const route = orderedRoutePoints(trip), at = route.findIndex(p => p.id === point.id);
        // The search keeps its area: the rider chose it, not this move.
        map?.fitCoordinates(route.slice(Math.max(0, at - 1), at + 2).map(p => p.coordinate), true);
    }

    function movePoint(id: string, coordinate: Coordinate) {
        session.movePoint(id, coordinate);
        drawNext = false;
        afterEdit();
        const point = trip.points.find(p => p.id === id);
        if (point) { void session.nameVisit(point); void nameEndpoint(point); }
    }

    function removePoint(id: string) {
        commitNamed(removeRoutePoint(trip, id, coordinate => map?.placeName(coordinate)));
        if (selectedId === id) clearSelection();
    }

    function chooseEndpoint(kind: 'start' | 'finish') {
        const coordinate = spot?.coordinate ?? selectedPlace?.coordinate;
        if (!coordinate) return;
        commit(setEndpoint(trip, kind, coordinate, selectedPlace?.label, selectedPlace && placeRef(selectedPlace)));
        void nameEndpoint(trip.points.find(p => p.kind === kind)!);
        showRoute = true;
        clearSelection();
        exitSearch();
    }

    async function newPlan() {
        if (!await leave() || !await session.newPlan()) return;
        libraryOpen = false;
    }

    function rename(id: string, label: string) {
        commit({ ...trip, points: trip.points.map(p => p.id === id ? { ...p, label, autoLabel: undefined } : p) });
    }

    function changeKind(kind: EditableKind) {
        const point = selectedPoint;
        if (!point) return;
        if (kind === 'night') {
            pendingSource = point.id;
            pending = [...point.coordinate];
            selectedId = 'pending';
            return;
        }
        // A night point takes a fresh id, so its `night-N` id stays free for pinning.
        const id = point.kind === 'night' ? crypto.randomUUID() : point.id;
        const autoLabel = kind === 'waypoint' && (point.kind === 'via' || point.autoLabel);
        const label = autoLabel && !isWaypointLabel(point.label) ? waypointLabel(trip.points) : point.label;
        const next = replacePoint(trip, session.line, point.id, { ...point, id, kind, stages: undefined, night: undefined, label, autoLabel: autoLabel || undefined,
            ...kind === 'via' && { placeId: undefined, placeKind: undefined } });
        commit(next);
        selectedId = id;
        void session.nameVisit(next.points.find(p => p.id === id)!);
    }

    function changePlan(next: Trip) {
        commit(next);
        clampNight();
    }

    /** "One way" removes the points of the way back, and can make a shaping point the finish. */
    function changeShape(next: Trip) {
        clearSelection();
        changePlan(next);
        nameVisits(next);
    }

    function locate() {
        return new Promise<'denied' | 'unavailable' | undefined>(resolve => {
            if (!navigator.geolocation) { resolve('unavailable'); return; }
            navigator.geolocation.getCurrentPosition(({ coords }) => {
                here = { coordinate: [coords.longitude, coords.latitude], at: Date.now() };
                resolve(undefined);
            }, error => resolve(error.code === error.PERMISSION_DENIED ? 'denied' : 'unavailable'), { timeout: 10000 });
        });
    }

    /** Applies the changes that `make` gives as one Undo step, and gives their description; none when they fail, or when the
     * plan or what `still` checks changed meanwhile, with the reason in `queryApplyError`. */
    async function applyChanges(make: () => Promise<{ changes: QueryChange[]; description: string }>, still = () => true): Promise<string | undefined> {
        if (applyingQuery) return;
        const before = trip;
        applyingQuery = true; queryApplyError = '';
        try {
            const { changes, description } = await make();
            const next = await applyQueryChanges(before, session.line, changes, plan => session.calculate(plan, new AbortController().signal));
            if (before !== trip) throw new Error('The route changed. Review the search again.');
            if (!still()) throw new Error('The search changed.');
            if (changes.some(change => change.op === 'route')) { exploreBack = undefined; restedStart = weekStart = 1; fitWeek = false; }
            session.commit(next.trip, next.line);
            showInWeek(changes.find(change => change.day !== undefined)?.day);
            afterEdit();
            return description;
        } catch (error) { queryApplyError = (error as Error).message; }
        finally { applyingQuery = false; }
    }

    /** "Apply" of a change of the plan that the slots cannot hold. The search ends. */
    async function applySearch() {
        const answer = $state.snapshot(searchState.answer), changes = answer?.changes;
        if (!changes) return;
        const applied = await applyChanges(async () => ({ changes, description: answer.description ?? 'Query applied' }),
            () => JSON.stringify(changes) === JSON.stringify(searchState.answer?.changes));
        if (applied) { exitSearch(); clearSelection(); }
    }

    /** Runs an edit of the plan from the list of the search, and keeps the search when the plan changes its type. */
    async function keepingSearch(edit: () => unknown) {
        keepSearch = true;
        try { await edit(); await tick(); }
        finally { keepSearch = false; }
    }

    /** The action of "Find" on a place of the list; "Find" itself adds it as a stop. The list stays, with what changed. */
    function actOn(place: SearchPlace) {
        const slots = searchSlots, view = { exploreBack, weekStart, restedStart };
        return keepingSearch(async () => {
            const text = await applyChanges(async () => {
                // A route goes from the rider, else from the start: with no start, the page asks for the position first.
                if (slots.act === 'route' && !searchContext.here && !queryPlan.points.some(point => point.kind === 'start')) await locate();
                return placeChange(slots.act ?? 'add_point', $state.snapshot(place), queryPlan, $state.snapshot(searchContext.here), slots.endDay);
            });
            if (text) searchDone = { text, slots, view };
        });
    }

    /** "Undo" of the line after an action. */
    function undoAction() {
        const view = searchDone?.view;
        return keepingSearch(() => {
            undo();
            if (view) ({ exploreBack, weekStart, restedStart } = view);
        });
    }

    async function focusMore() {
        await tick();
        document.querySelector<HTMLElement>('.trip-bar .menu > button')?.focus();
    }

    function keyboard(event: KeyboardEvent) {
        if (!active || asking || (event.target as HTMLElement)?.closest('input, select, textarea')) return;
        if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'z') {
            event.preventDefault();
            if (event.shiftKey) redo();
            else undo();
        }
        // Escape goes back one level wherever the focus is: an open stop, then its night, then an open day. The map
        // prevents the default when Escape closes its route details or its place list: that is the level. A map selection
        // or mode closes before the selected part, which `Lanes` clears unless the default is prevented.
        if (event.key === 'Escape' && !event.defaultPrevented) {
            if (selectedId || mapMode) event.preventDefault();
            else if (!part) {
                if (openStop) stopId = null;
                else if (seamNight !== null) stopChoosing();
                else if (focusedDay) showAllDays();
            }
            clearSelection();
        }
    }

    // TrailView opens at a point where the rider drops the binoculars or picks on the map, and grows from that point of the viewport.
    // The map keeps its view inside the release bounds, so every point on it is in the TrailView area.
    let trailView = $state.raw<{ at: Coordinate; origin: [number, number]; near: Near } | null>(null);
    let trailViewControl = $state<TrailViewControl>();

    function openTrailView(at: Coordinate, origin: [number, number]) {
        if (mapMode?.kind === 'look') mapMode = null;
        trailView = { at, origin, near: { metresPerPx: map?.metresPerPixel(at[1]) ?? 0, route: showRoute ? coordinates : [], overlay: { colours: routeColours(view.line, days), nights: routeNights(trip), profile: profileSamples(view.line) } } };
    }

    /** The binoculars without a drag turn the pick on the map on and off. */
    function binoculars(touch: boolean) {
        if (mapMode?.kind === 'look') mapMode = null;
        else {
            clearSelection();
            mapMode = { kind: 'look', touch };
        }
    }

</script>

<svelte:window onkeydown={keyboard} bind:innerHeight={viewportHeight} bind:innerWidth={viewportWidth} />

<div class="planner-shell" style:--side-width={`${Math.min(sideWidth, maxSide)}px`} style:--map-min={`${mapMin}px`} style:--drawer-min={`${drawerOpen ? minProfile : DRAWER_CLOSED}px`}>
    {#key planId}
    <TripBar
        {trip} name={session.plan.name} stored={session.stored} canSave={session.canSave} ready={session.ready && !session.busy} busy={calculating}
        canUndo={session.canUndo} canRedo={session.canRedo} onUndo={undo} onRedo={redo}
        onSave={save} onRename={renameRoute} more={[
            { label: 'New route', disabled: !trip.points.length, run: newPlan },
            { label: 'Open route…', run: openLibrary },
            { label: 'Import GPX or plan…', run: pickFiles },
            { label: 'Save a copy…', rule: true, disabled: !trip.points.length, run: saveCopy },
            { label: 'Discard changes', disabled: !session.changed, run: discard },
            ...hasTrailView(config) && canRide() && trip.bike !== 'hiking' ? [{ label: 'Ride indoors', note: 'On a trainer, in TrailView', rule: true, disabled: coordinates.length < 2,
                run: () => void rideIndoors(session.snapshot()).catch((error: unknown) => notice = error instanceof Error ? error.message : String(error)) }] : [],
        ]}
    />
    {/key}
    <main aria-busy={!session.ready}>
        <input hidden type="file" multiple accept=".obcplan,.gpx,application/json,application/gpx+xml" aria-label="Import plan or GPX files" bind:this={picker} onchange={() => {
            const files = [...picker.files ?? []];
            picker.value = '';
            if (files.length) void importFiles(files);
        }} />
        {#if libraryOpen}
            <LibraryPanel plans={session.plans} unreadable={session.unreadable} onDeleteUnreadable={() => { if (window.confirm('Delete the saved routes that cannot be read? This cannot be undone.')) void session.removeUnreadable(); }} activeId={planId} busy={session.busy} error={session.libraryError}
                onClose={() => libraryOpen = false} onOpen={plan => openPlan(plan.id)} onRename={(plan, name) => session.rename(plan, name)} onDuplicate={duplicate}
                onDelete={plan => session.remove(plan)} onImport={pickFiles} gpxNames={session.gpxLines?.map(line => line.name) ?? null}
                onGpx={roads => roads === null ? session.gpxLines = null : importGpx(roads)} onDownload={plan => session.download(plan)} />
        {/if}
        <aside class="planner-pane" aria-label="Trip planning" inert={!session.ready || session.busy}>
            <div class="query-slot" style:display={seamNight !== null ? 'none' : 'contents'}><Query bind:this={searchBox} bind:searchState={searchState} bind:slots={searchSlots} context={searchContext} selection={calloutCoordinate ? { anchor: calloutCoordinate } : undefined} {searching} revision={searchRevision} viewRevision={searchViewRevision} onSearch={() => { searchView ??= 'restore'; queryApplyError = ''; }} onClear={clearSearch} onLocation={locate} onPlace={place => { exitSearch(); selectPlace(place); }} /></div>
            {#if !searching && seamNight === null}
                <div class="settings obc-frame">
                    {#key planId}<RoutePreferences {trip} onChange={edit} />{/key}
                    {#if hasEndpoints && !focusedDay}<RouteNotes notes={routeNotes} shown={shownNote} onShow={showNote} onPreview={note => previewNote = note} />{/if}
                </div>
            {/if}
            {#if exploreBack && hasEndpoints && !searching && seamNight === null}
                <button type="button" class="back-to-routes" onclick={() => router.go(ROUTES.explore, { explore: exploreBack })}><Icon name="back" size={15} />Find another route</button>
            {/if}
            {#if searching}
                <div class="pane-scroll">
                    <QueryResults attribution={config.attribution} state={searchState} days={queryPlan.days} {theme} {selectedId} {hoveredId} onHover={(id) => hoveredId = id} onSelect={selectPlace} applying={applyingQuery} applyError={queryApplyError} onApply={applySearch}
                        action={searchSlots.act || hasEndpoints ? { button: searchSlots.endDay ? `End Day ${searchSlots.endDay} here` : ACTS[searchSlots.act ?? 'add_point'].button, chosen: !!searchSlots.act,
                            check: place => placeCheck(searchSlots.act ?? 'add_point', place, queryPlan, trip, searchSlots.endDay) } : undefined}
                        done={searchDone && sameValue(searchDone.slots, searchSlots) ? searchDone.text : ''} onAct={actOn} onUndo={undoAction} onMore={() => searchBox?.more()} onRetry={() => searchBox?.retry()} onStretch={stretch => searchBox?.setStretch(stretch)} />
                </div>
            {:else if !hasEndpoints}
                <div class="start-plan obc-empty pane-scroll">
                    <Icon name="route" size={26} />
                    <h2>{stops.length ? `Choose your ${nextEndpoint}` : 'Where do you want to go?'}</h2>
                    <p>{stops.length ? `Now set your ${nextEndpoint}.` : 'Click the map or search to set your start.'}</p>
                    {#each stops as { point } (point.id)}
                        <button type="button" class="chosen-endpoint" onclick={() => inspectPoint(point)}>
                            <Icon name="pin" size={18} /><span><small>{point.kind === 'start' ? 'Start' : 'Finish'}</small><strong>{point.label}</strong></span><Icon name="chevron" size={16} />
                        </button>
                    {/each}
                </div>
            {:else}
                {#if !currentRoute && session.routeError}
                    <div class="route-status" role="status">
                        <p>{session.routeError}</p>
                        {#if session.canUndo}<button type="button" class="obc-key obc-small" onclick={undo}>Undo last change</button>{/if}
                        <button type="button" class="obc-key obc-small" onclick={() => session.retry()}>Retry routing</button>
                        <p>Move a point or choose another place in {config.name}.</p>
                    </div>
                {/if}
                {#if !focusedDay && seamNight === null}
                    <!-- The rider's trip, not `planned`: a change must not keep the suggested nights as day ends. -->
                    <div class="trip-settings"><TripRow {trip} line={session.line} onChange={changePlan} onShape={changeShape}
                        onDays={next => { changePlan(next); map?.fitRoute(); }}
                        onLimit={() => notice = `${maxRidingDays} days is the most a trip can have`} />
                        {#if multi && trip.days > partDays}<p class="device-parts">Goes to the device in 2 parts</p>{/if}</div>
                {/if}
                <div class="pane-scroll" inert={multi && calculating}>
                    {#if itineraryShown}
                        <Itinerary
                            bind:this={itinerary} bind:preview trip={planned} line={visualRoute} {days} {theme} {expandedDay} {nights} {conflicts} {revealId} {hoveredId} onHover={(id) => hoveredId = id}
                            week={weekShown} onWeek={moveWeek}
                            onToggle={showDay} onOverview={showAllDays}
                            onInspect={inspectPoint}
                            onShowEnd={showDayEnd}
                            onShowConflict={([before, after]) => map?.fitCoordinates([before.coordinate, after.coordinate])}
                            onSplit={session.line ? splitDayAt : undefined}
                        />
                    {:else}
                        <RouteList {stops} {multi} loop={!!trip.loop} {selectedId} {hoveredId} onHover={(id) => hoveredId = id} measured={!!currentRoute} onInspect={inspectPoint}
                            onReorder={reorder} onRename={rename} onRemove={removePoint} />
                    {/if}
                </div>
            {/if}
        </aside>
        <Resize value={Math.min(sideWidth, maxSide)} min={320} max={maxSide} axis="x" label="Sidebar width" onResize={(value) => sideWidth = value} />
        <section inert={!session.ready || session.busy} class="geography" aria-label="Map and elevation" aria-busy={hasEndpoints && !currentRoute}>
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div class="map-area" bind:clientHeight={mapHeight} style:--map-height={`${mapHeight}px`} ondragover={dragOver} ondrop={drop}
                ondragleave={event => { if (!event.currentTarget.contains(event.relatedTarget as Node | null)) dropping = false; }}>
                <PlannerMap {active}
                    bind:this={map} {part} {searchRing} {segments} gaps={gaps.map(gap => gap.coordinates)} {coordinates} points={mapPoints} action={selectedId === 'add' ? probe?.kind : undefined} {selectedId} {hoveredId} onPointHover={(id) => hoveredId = id} callout={calloutCoordinate} {drawing}
                    {theme} {contours} {slopeAngle} {wayLayer} {mapOverlays} dataLayer={{ layers: dataLayers, shown: dataLayer, date: shownDate, notes: layerNotes }} bottomInset={legends.length ? legendsHeight + legendBottom : legendBottom - 8} bottomKept={dateHeight ? dateHeight + legendBottom : 0} onZoom={zoom => mapZoom = zoom} accessMode={trip.bike === 'hiking' ? 'walking' : 'cycling'} {showRoute} {hoverProgress} highlightedLines={highlighted} surfaceHighlight={!!litSurface} pickMode={picking} routingPackage={currentRoute?.package}
                    onPick={mapMode?.kind === 'look' ? openTrailView : null}
                    highlightedPlaceIds={searching ? results.map(result => result.place.id) : []}
                    placeKinds={placeChoice.kinds} highlightedKind={placePreview ?? placeChoice.highlight}
                    routing={calculating} draw={drawNext}
                    onBounds={(bounds, preserveSearch) => { viewBounds = bounds; if (!preserveSearch) searchViewRevision++; }} onEmptyClick={emptyClick} onPointSelect={selectPoint} onPointMove={movePoint} onPointPreview={(id, coordinate) => coordinate ? session.previewMove(id, coordinate) : session.cancelPreview()} onDayEndDrag={moveDayEnd}
                    onLegClick={legClick} onInsert={(legEndId, coordinate) => insert(legEndId, coordinate, true)} onDrawn={drawn} onPlaceClick={choosePlace}
                    onRiderMove={() => { nightToShow = null; if (searching) searchView = 'keep'; }} onMoveStart={() => fitWeek = false} onRouteHover={progress => mapHover = progress}
                    {week} activeNight={seamNight ?? focusedDay?.number ?? null} lit={week ? litDay : null} onDayClick={showDay}
                    {towns} {litStop} onStopHover={id => litStop = id} onStopOpen={id => nights.open(id)}
                >
                    {#snippet popup()}
                        {#if calloutKind}
                            {#key selectedId}
                                <MapCallout
                                    kind={calloutKind} takeFocus={calloutKind !== 'stay'} trip={withProposals(trip, session.line, proposals)} line={session.line} {days} {night} {legMode}
                                    onEndpoint={chooseEndpoint} point={selectedPoint} place={selectedPoint ? pointPlace : selectedPlace} coordinate={calloutKind === 'add' ? spot?.coordinate : previewCoordinate} {detailsError}
                                    onClose={clearSelection}
                                    onAddHere={addHere} onProbe={(kind, night) => probe = kind ? { kind, night } : null}
                                    onLegMode={setLeg}
                                    onInsert={() => insert(spot!.legEndId!, spot!.coordinate)}
                                    onLoop={closeToStart}
                                    onLoopStart={() => { const { legEndId, coordinate } = spot!; clearSelection(); commit(startLoopHere(trip, legEndId!, coordinate, map?.placeName(coordinate))); }}
                                    onPick={pickOnMap}
                                    onChooseNight={() => nights.choose(night)}
                                    onStay={stayHere}
                                    onAddVisit={addVisit}
                                    onRename={label => rename(selectedPoint!.id, label)}
                                    onKind={changeKind}
                                    onRemove={() => removePoint(selectedPoint!.id)}
                                >
                                    {#snippet extra()}
                                        {#if dataLayer && calloutKind === 'add'}
                                            <LayerInspect compact chart={pinChart} date={shownDate} icon={dataLayer.icon} error={dataLayer.error} />
                                        {/if}
                                    {/snippet}
                                </MapCallout>
                            {/key}
                        {/if}
                    {/snippet}
                </PlannerMap>
                <div class="map-controls" aria-label="Map controls">
                    <div class="obc-join obc-column">
                        <button type="button" class="obc-key obc-square" onclick={() => map?.zoomBy(1)} aria-label="Zoom in"><Icon name="plus" /></button>
                        <button type="button" class="obc-key obc-square" onclick={() => map?.zoomBy(-1)} aria-label="Zoom out"><Icon name="minus" /></button>
                    </div>
                    <button type="button" class="obc-key obc-square" disabled={!trip.points.length} onclick={() => {
                        showRoute = true;
                        if (focusedDay) showDay(focusedDay.number);
                        else if (coordinates.length) map?.fitRoute();
                        else map?.fitCoordinates(trip.points.map(p => p.coordinate));
                    }} aria-label={focusedDay ? `Show day ${focusedDay.number} on map` : 'Show whole route'}><Icon name="fit" /></button>
                    <button type="button" class="obc-key obc-square" disabled={!hasEndpoints} aria-label={showRoute ? 'Hide route' : 'Show route'} aria-pressed={showRoute} onclick={() => showRoute = !showRoute}><Icon name="eye" /></button>
                    <MapSettings {theme} {dataLayers} bind:shownLayer={shownLayerId} bind:mapOverlays bind:contours bind:slopeAngle ways={!!config.layers.ways} bind:wayLayer />
                    <PlaceKinds bind:preview={placePreview} />
                    {#if hasTrailView(config)}
                        <TrailViewControl bind:this={trailViewControl} active={mapMode?.kind === 'look'} onActivate={binoculars}
                            onDrop={(x, y) => { const at = map?.coordinateAtScreen(x, y); if (at) openTrailView(at, [x, y]); return !!at; }} />
                    {/if}
                </div>
                {#if legends.length}
                    <div class="map-legends" bind:clientHeight={legendsHeight} style:bottom={`${legendBottom}px`}>
                        <MapLegends {legends} room={mapHeight - legendBottom - (dateHeight ? dateHeight + 8 : 0)} reserve={trip.points.length ? 210 : 16} />
                        {#if dataLayer && layerYear}
                            <div bind:clientHeight={dateBarHeight}><LayerDateBar date={shownDate} year={layerYear} variable={dataLayer.variable} onDate={(date) => layerDate = date} /></div>
                        {/if}
                    </div>
                {/if}
                {#if network}
                    <div class="map-legends network" bind:clientHeight={networkHeight} style:--line-share={`${networkShare.line * 100}%`} style:--band-share={`${networkShare.band * 100}%`}>
                        <MapLegends legends={[network]} room={mapHeight} reserve={0} />
                    </div>
                {/if}
                {#if dropping}
                    <div class="drop-frame"><strong>Drop to open</strong><span>One file is a route. Several files are a trip.</span></div>
                {/if}
                <div class="map-chips">
                    {#if mapMode}
                        <div class="mode-chip obc-float" role="status">
                            {mapMode.kind === 'night' ? `Click the route or the map to end day ${night} here · Esc`
                                : mapMode.kind === 'draw' ? 'Drag to draw · Release to finish · Esc cancels'
                                : mapMode.touch ? 'Tap the map for TrailView' : 'Click the map to open TrailView · Enter opens the map centre · Esc'}
                            <button type="button" onclick={() => mapMode = null}>Cancel</button>
                        </div>
                    {/if}
                    {#if session.saveError || notice || routingMessage}
                        <div class="map-note obc-line" class:obc-warn={!!session.saveError} role="status">
                            {session.saveError || [notice, routingMessage].filter(Boolean).join(' · ')}
                            {#if session.saveError}<button type="button" onclick={() => session.download()}>Download plan file</button>{/if}
                        </div>
                    {/if}
                </div>
            </div>
            <Resize value={drawerHeight} min={DRAWER_CLOSED} max={maxProfile} axis="y" label="Elevation height" onResize={resizeProfile} />
            {#if !visualRoute}
                <section class="empty-profile" aria-label="Elevation profile" style:height={`${drawerHeight}px`}>
                    <DrawerTitle title="Elevation & surface" open={emptyOpen} onToggle={() => emptyOpen = !emptyOpen} />
                    {#if emptyOpen}<div><Icon name="route" size={24} /><p>{hasEndpoints ? 'The profile appears when your route is ready.' : 'See the climbs and surfaces along your route.'}</p><small>{hasEndpoints ? routingStatus : stops.length ? `Choose a ${nextEndpoint} to see the profile.` : 'Choose a start and finish to get started.'}</small></div>{/if}
                </section>
            {:else}
            <Profile
                lineData={visualRoute} bike={shown.trip.bike} singleRoute={!multi} stageOf={day => dayStage(shown.trip, day)} height={drawerHeight} open={profileOpen} onToggle={() => profileOpen = !profileOpen} {total} days={displayDays} {theme}
                activeNight={focusedDay?.number ?? 0} {totals} {dayRoute}
                focus={focusedDay ? { from: focusedDay.from, to: focusedDay.to, label: `Day ${focusedDay.number}` } : null}
                onNight={openNight} onDayEndDrag={moveDayEnd} onHover={(progress) => hoverProgress = progress}
                {part} onPart={next => { if (active && (next || part)) searchBox?.setStretch(next && [next[0] * total, next[1] * total]); }} marker={mapHover} bind:surface={litSurface} week={weekShown}
            >
                {#snippet tripStrip()}
                    {#if week}<TripStrip days={displayDays} {week} {theme} startDate={trip.startDate} onMove={moveWeek} onHover={day => litDay = day} bind:dragging={stripDragging} />{/if}
                {/snippet}
                {#snippet strip(from, to, onHover)}
                    {#if dataLayer?.strip}<LayerStrip layer={dataLayer} line={visualRoute} samples={routeSamples} {total} date={shownDate} {theme} {from} {to} {onHover} />{/if}
                {/snippet}
            </Profile>
            {/if}
        </section>
    </main>
    {#if asking}
        <SaveWindow mode={asking.mode} name={session.plan.name} stored={session.stored} {trip} onAnswer={answer => { asking?.answer(answer); asking = null; }} />
    {/if}
    {#if trailView}
        <TrailViewWindow at={trailView.at} near={trailView.near} origin={trailView.origin} onClose={() => { trailView = null; trailViewControl?.focus(); }} />
    {/if}
</div>

<style>
    .start-plan { padding: 4px 20px 20px; }
    .empty-profile :global(svg) { color: var(--ink-soft); }
    .start-plan h2 { margin: 0; font: 700 19px/1.3 var(--sans); text-wrap: balance; }
    .start-plan p { margin: 0; color: var(--ink-soft); }
    .chosen-endpoint { display: flex; width: 100%; align-items: center; gap: 12px; margin-top: 20px; padding: 12px 8px; text-align: left; border-block: 1px solid var(--line); transition: background-color var(--tint) var(--arrive); }
    .chosen-endpoint:hover { background: var(--tan-1); }
    .chosen-endpoint > :global(svg) { color: var(--ink-faint); }
    .chosen-endpoint span { flex: 1; min-width: 0; overflow-wrap: anywhere; }
    .chosen-endpoint small, .chosen-endpoint strong { display: block; }
    .chosen-endpoint small { margin-bottom: 4px; color: var(--ink-soft); }
    .route-status { display: flex; flex-direction: column; align-items: flex-start; gap: 8px; margin: 0 16px 14px; color: var(--ink-soft); }
    .route-status p { margin: 0; }
    .empty-profile { flex: none; display: flex; flex-direction: column; align-items: flex-start; padding: 8px 24px; overflow: hidden; background: var(--panel); }
    .empty-profile div { flex: 1; align-self: stretch; display: flex; flex-direction: column; align-items: center; justify-content: center; text-align: center; }
    .empty-profile p { margin: 12px 0 4px; }
    .empty-profile small { color: var(--ink-soft); }

    button {
        padding: 0;
        border: 0;
        background: none;
        color: inherit;
    }
    .planner-shell {
        display: flex;
        flex-direction: column;
        height: 100%;
        min-width: 760px;
        /* Trip bar, map, separator and the minimum drawer height. */
        min-height: max(580px, calc(var(--page-bar-height) + var(--map-min) + 1px + var(--drawer-min)));
    }
    main {
        position: relative;
        display: grid;
        grid-template-columns: var(--side-width) 1px minmax(0, 1fr);
        flex: 1;
        min-height: 0;
    }
    .planner-pane {
        display: flex;
        flex-direction: column;
        min-height: 0;
        background: var(--parchment);
    }
    .settings, .trip-settings { flex: none; margin: 0 16px 14px; }
    .device-parts { margin: 8px 0 0; font-size: 13px; color: var(--ink-soft); }
    .back-to-routes { display: flex; align-items: center; gap: 6px; min-height: 32px; margin: -6px 10px 8px; padding: 0 6px; border-radius: var(--radius-control); color: var(--ink-soft); font-size: 13px; text-align: left; transition: background-color var(--tint) var(--arrive); }
    .back-to-routes:hover { background: var(--tan-1); color: var(--ink); }
    /* The legends, and the date bar of the conditions layer under them. Clear of the map controls column, which reaches the bottom on a
       short map, and of the scale bar and the key of the credits. The map reaches the clicks beside a legend. The stack is a container: its width sets the layout of a frame
       (`MapLegends`). */
    .map-legends { position: absolute; left: 12px; right: 62px; z-index: 2; display: grid; gap: 8px; pointer-events: none; container-type: inline-size; }
    .map-legends.network { left: 118px; bottom: 10px; }
    /* The open credits of the map take the place of the legends and the date bar. A callout that the room over them would
       cut takes the place of the legends only: the date bar is a control, and it stays. */
    .map-area:has(:global(.maplibregl-compact-show)) .map-legends, .map-area:has(:global(.map-callout.whole)) .map-legends > :global(.legends) { visibility: hidden; }
    .map-legends > div { pointer-events: auto; }
    .pane-scroll {
        flex: 1;
        min-height: 0;
        overflow: auto;
    }
    .geography {
        display: flex;
        flex-direction: column;
        min-width: 0;
        min-height: 0;
    }
    .map-area {
        position: relative;
        flex: 1;
        min-height: var(--map-min);
    }
    .drop-frame {
        position: absolute;
        inset: 16px;
        z-index: 5;
        display: grid;
        place-content: center;
        gap: 4px;
        border: 3px dashed var(--rust);
        border-radius: var(--radius-frame);
        background: color-mix(in srgb, var(--panel) 85%, transparent);
        color: var(--ink);
        text-align: center;
        pointer-events: none;
    }
    .drop-frame strong { font-size: 18px; }
    .drop-frame span { color: var(--ink-soft); }
    /* A column of square keys; a key that opens a panel opens it to the left of the column, over the notes. */
    .map-controls {
        position: absolute;
        top: 12px;
        right: 12px;
        z-index: 4;
        display: flex;
        flex-direction: column;
        gap: 8px;
    }
    .map-chips {
        position: absolute;
        top: 12px;
        left: 12px;
        right: 62px;
        z-index: 3;
        display: flex;
        flex-direction: column;
        align-items: flex-start;
        gap: 8px;
        pointer-events: none;
    }
    .mode-chip, .map-note {
        pointer-events: auto;
    }
    /* A mode of the map says how to use it and how to leave it, as a note over the map. */
    .mode-chip {
        display: flex;
        align-items: center;
        gap: 12px;
        min-height: 32px;
        padding: 4px 11px;
        font-weight: 700;
    }
    .mode-chip button {
        color: inherit;
        text-decoration: underline;
        text-underline-offset: 3px;
    }
    @media (max-width: 760px) {
        .planner-shell { min-width: 0; height: auto; min-height: 100%; }
        main { grid-template-columns: minmax(0, 1fr); }
        main > :global([aria-label="Sidebar width"]) { display: none; }
        /* The open date popover of the trip row can be taller than the pane: the pane scrolls. */
        .planner-pane { max-height: 50dvh; overflow-y: auto; }
        .geography { height: 75dvh; }
    }
</style>
