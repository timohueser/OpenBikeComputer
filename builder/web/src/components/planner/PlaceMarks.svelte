<script lang="ts">
    import { onMount, untrack } from 'svelte';
    import type { TransitionConfig } from 'svelte/transition';
    import type { GeoJSONSource, Map as MapLibre } from 'maplibre-gl';
    import type { FeatureCollection, Point } from 'geojson';
    import { CELL, DISC, FIRST_LEVEL, LINE, PER_LINE, ROW_LEVEL, covered, groupPlaces, joined, marksAt, seatAt, type Mark, type TilePlace, type Tree } from '../../lib/planner/place-groups';
    import { placeId, placeTile, placeTileKeys } from '../../lib/planner/place-index';
    import { placeCategories, poiKinds, type PlaceCategory } from '../../lib/planner/poi-kinds';
    import type { Coordinate } from '../../lib/planner/map-types';
    import { speed, still as reducedMotion, travel } from '../../lib/ui/motion';
    import PlaceDisc from './PlaceDisc.svelte';

    let { map, ready, theme, url, kinds, highlight, pinned, still, onOpen }: {
        map: MapLibre;
        /** The style is loaded. */
        ready: boolean;
        theme: 'light' | 'dark';
        /** The address of the place tiles. */
        url: string;
        /** The kinds that are on, with the highlighted kind. */
        kinds: PlaceCategory[];
        highlight: PlaceCategory | null;
        /** The ids of the places that a pin of the map shows, such as a visit: no mark draws or counts them. */
        pinned: string[];
        /** While true, the marks take no pointer events. */
        still: boolean;
        onOpen: (coordinate: Coordinate, places: TilePlace[], opener: HTMLButtonElement) => void;
    } = $props();

    const levelOf = () => Math.floor(map.getZoom());

    /** A mark that splits off or joins another at a change of the zoom, with the place of that other mark. */
    type Shown = Mark & { partner?: Coordinate };

    let root: HTMLDivElement;
    let level = $state(untrack(levelOf));
    let shown = $state.raw<Shown[]>([]);
    // The keys of the shown marks inside the map itself, without the margin: only these take the keyboard focus.
    let inView = $state.raw(new Set<string>());
    let focused = $state('');
    const quiet = $derived(kinds.filter(kind => kind !== highlight));
    // A new list of the same ids keeps the groups.
    const pins = $derived([...pinned].sort().join(' '));
    const skipped = $derived(new Set(pins.split(' ')));
    const active = $derived(kinds.length > 0 && (level >= ROW_LEVEL || (!!highlight && level >= FIRST_LEVEL)));
    // The icons of rows under a disc of the highlighted kind that come clear of it with more zoom: these are not drawn.
    let under = $state.raw(new Set<string>());
    const ids = $derived(shown.filter(mark => inView.has(mark.key)).flatMap(mark => mark.icons.map((_, index) => `${mark.key}/${index}`)).filter(id => !under.has(id)));
    // All marks in the map are one stop of the Tab key: the last focused button, or the first.
    const stop = $derived(ids.includes(focused) ? focused : ids[0]);

    /** The places of the loaded tiles of the view with its margin. */
    const tiles = new Map<string, TilePlace[]>();
    /** The groups of all loaded places, made once asked for: a border of tiles parts no marks that overlap. */
    let trees: { discs?: Tree; rows?: Tree } = {};
    /** The groups and the zoom of the shown marks, and the number of joins in force at that zoom. */
    let drawn: { discs?: Tree; rows?: Tree; zoom: number; joins: number } = { zoom: 0, joins: 0 };
    let wanted = new Set<string>();
    let refreshes = 0;
    const placed = new Map<HTMLElement, Mark>();
    let press: { x: number; y: number } | undefined;

    function viewBounds(): [number, number, number, number] {
        const bounds = map.getBounds(), west = bounds.getWest(), south = bounds.getSouth(), east = bounds.getEast(), north = bounds.getNorth();
        const x = (east - west) * .3, y = (north - south) * .3;
        return [west - x, south - y, east + x, north + y];
    }

    async function refresh() {
        const run = ++refreshes;
        if (!active) {
            tiles.clear();
            trees = {};
            wanted = new Set();
            render();
            return;
        }
        const keys = await placeTileKeys(url, viewBounds()).catch(() => []);
        if (run !== refreshes) return;
        wanted = new Set(keys);
        for (const key of tiles.keys()) {
            if (wanted.has(key)) continue;
            tiles.delete(key);
            trees = {};
        }
        render();
        for (const key of keys) {
            if (tiles.has(key)) continue;
            // A tile that fails shows nothing; the next refresh asks for it again.
            placeTile(url, key).then(places => {
                if (!wanted.has(key) || tiles.has(key)) return;
                tiles.set(key, places);
                trees = {};
                render();
            }, () => {});
        }
    }

    /** The groups of the highlighted kind, or of the quiet kinds, without the places that a pin shows. */
    function group(disc: boolean): Tree {
        const places = [...tiles.values()].flat().filter(place => (disc ? place.category === highlight : quiet.includes(place.category))
            && !skipped.has(placeId(place.id)));
        return groupPlaces(places, disc);
    }

    const joins = (zoom: number, ...groups: (Tree | undefined)[]) => groups.reduce((sum, tree) => sum + (tree ? joined(tree, zoom) : 0), 0);

    function render() {
        const zoom = map.getZoom(), bounds = viewBounds();
        const discs = active && highlight ? trees.discs ??= group(true) : undefined;
        const rows = active && zoom >= ROW_LEVEL ? trees.rows ??= group(false) : undefined;
        const marks: Shown[] = [discs, rows].flatMap(tree => tree ? marksAt(tree, zoom, bounds) : []).sort((a, b) => b.lat - a.lat || a.lon - b.lon);
        // A mark that leaves slides only where this render finds its partner.
        for (const mark of shown) delete mark.partner;
        if (zoom !== drawn.zoom) {
            const before = new Set(shown.map(mark => mark.key)), after = new Set(marks.map(mark => mark.key));
            // The mark at `at` that holds the seat of `mark`, when its groups are those drawn, `mark` shows at `at` and
            // that mark is among `keys`.
            const join = (mark: Shown, at: number, keys: Set<string>) => {
                const tree = mark.disc ? discs : rows;
                if (!tree || tree !== (mark.disc ? drawn.discs : drawn.rows)) return;
                const seat = tree.places[seatAt(tree, mark.seat, at)];
                if (tree.first[mark.seat] <= Math.floor(at) && keys.has(`${mark.key[0]}${seat.id}`)) mark.partner = [seat.lon, seat.lat];
            };
            for (const mark of marks) if (!before.has(mark.key)) join(mark, drawn.zoom, before);
            // A mark that goes keeps its object until it has left, so the partner of its way out goes on it.
            for (const mark of shown) if (!after.has(mark.key)) join(mark, zoom, after);
        }
        drawn = { discs, rows, zoom, joins: joins(zoom, discs, rows) };
        shown = marks;
        cover(zoom);
        const view = map.getBounds();
        inView = new Set(shown.filter(mark => view.contains([mark.lon, mark.lat])).map(mark => mark.key));
        showNames();
    }

    const showNames = () => (map.getSource('place-marks') as GeoJSONSource | undefined)?.setData(names());

    /** Finds the icons under a disc; true when they changed. A step of the zoom seldom changes them. */
    function cover(zoom: number) {
        const next = covered(shown, zoom, map.getMaxZoom()), same = next.size === under.size && [...next].every(id => under.has(id));
        if (!same) under = next;
        return !same;
    }

    /** A zoom changes the marks only where it crosses a join or a level, and the icons under a disc with each step. */
    function zoomed() {
        const zoom = map.getZoom();
        level = levelOf();
        if (Math.floor(zoom) !== Math.floor(drawn.zoom) || joins(zoom, drawn.discs, drawn.rows) !== drawn.joins) render();
        else if (cover(zoom)) showNames();
    }

    /** A mark that splits off slides out of the mark that it leaves, and a mark that joins another slides into it; both
     * fade. With reduced motion they only fade. */
    function slide(_node: Element, mark: Shown): TransitionConfig {
        if (!mark.partner) return {};
        const from = map.project([mark.lon, mark.lat]), to = map.project(mark.partner), [x, y] = reducedMotion() ? [0, 0] : [to.x - from.x, to.y - from.y];
        return { duration: reducedMotion() ? speed.tint : speed.open, easing: travel, css: (t, u) => `opacity: ${t}; translate: ${x * u}px ${y * u}px` };
    }

    const lines = (mark: Mark) => Math.ceil(mark.icons.length / PER_LINE);
    const box = (mark: Mark) => mark.disc ? [DISC, DISC] : [Math.min(mark.icons.length, PER_LINE) * CELL, lines(mark) * LINE];

    /** A clear box as large as each mark keeps the labels of the map off it; a mark of one place has its name below. */
    function names(): FeatureCollection<Point> {
        return {
            type: 'FeatureCollection', features: shown.map(mark => {
                const [width, height] = box(mark), only = mark.icons.length === 1 && mark.icons[0].places.length === 1 ? mark.icons[0].places[0] : undefined;
                return {
                    type: 'Feature', geometry: { type: 'Point', coordinates: [mark.lon, mark.lat] },
                    properties: { box: `place-box-${width}-${height}`, offset: [0, (height / 2 + 3) / 11], name: under.has(`${mark.key}/0`) ? '' : only?.name ?? '' },
                };
            }),
        };
    }

    function installNames() {
        if (map.getSource('place-marks')) return;
        const dark = theme === 'dark';
        const before = map.getLayer('contour-labels') ? 'contour-labels' : undefined;
        map.addSource('place-marks', { type: 'geojson', data: names() });
        map.addLayer({
            id: 'planner-place-names', type: 'symbol', source: 'place-marks', minzoom: ROW_LEVEL,
            layout: { 'text-field': ['get', 'name'], 'text-font': ['Noto Sans Regular'], 'text-size': 11, 'text-anchor': 'top', 'text-offset': ['get', 'offset'] },
            paint: { 'text-color': dark ? '#f2efe3' : '#1c1b14', 'text-halo-color': dark ? '#201f17' : '#ffffff', 'text-halo-width': 1.2 },
        }, before);
        // The boxes draw over the names, so the map places them first: no name, and no label of the map, covers a mark.
        map.addLayer({ id: 'planner-place-boxes', type: 'symbol', source: 'place-marks', layout: { 'icon-image': ['get', 'box'], 'icon-allow-overlap': true, 'icon-padding': 0 } }, before);
    }

    /** Centres the mark on its point. The `translate` property stays free for its slide. */
    function position(element: HTMLElement, mark: Mark) {
        const { x, y } = map.project([mark.lon, mark.lat]), ratio = devicePixelRatio;
        element.style.transform = `translate(${Math.round(x * ratio) / ratio}px, ${Math.round(y * ratio) / ratio}px) translate(-50%, -50%)`;
    }

    const track = (mark: Mark) => (element: HTMLElement) => {
        placed.set(element, mark);
        position(element, mark);
        return () => { placed.delete(element); };
    };

    function label(places: TilePlace[], category: PlaceCategory) {
        if (places.length > 1) return `${places.length} places, ${placeCategories[category].plural}`;
        const sort = poiKinds[places[0].kind].label;
        return places[0].name ? `${places[0].name}, ${sort}` : sort;
    }

    function open(event: MouseEvent) {
        const button = (event.target as Element).closest('button');
        if (!button) return;
        event.stopPropagation();
        // A focused mark takes Enter while the rider draws or picks.
        if (still) return;
        // A keyboard click has no pointer; a pan that starts on a mark is no click.
        if (event.detail && press && Math.hypot(event.clientX - press.x, event.clientY - press.y) > 5) return;
        const [key, index] = button.dataset.id!.split('/'), mark = shown.find(mark => mark.key === key)!;
        onOpen([mark.lon, mark.lat], mark.icons[Number(index)].places, button);
    }

    function arrow(event: KeyboardEvent) {
        const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[event.key];
        if (!step) return;
        event.preventDefault();
        event.stopPropagation();
        const buttons = [...root.querySelectorAll('button')].filter(button => ids.includes(button.dataset.id!));
        buttons[buttons.indexOf(document.activeElement as HTMLButtonElement) + step]?.focus({ preventScroll: true });
    }

    const pressed = (event: PointerEvent) => press = { x: event.clientX, y: event.clientY };

    onMount(() => {
        // After the canvas and before each pin and the popup, so those draw over every mark.
        map.getCanvas().after(root);
        // Svelte hands `onclick` and `onkeydown` to the root of the page, after the map container has seen the event.
        root.addEventListener('click', open);
        root.addEventListener('keydown', arrow);
        root.addEventListener('pointerdown', pressed);
        // A double click on a mark does not zoom the map.
        root.addEventListener('dblclick', event => event.stopPropagation());
        const move = () => placed.forEach((mark, element) => position(element, mark));
        map.on('move', move);
        map.on('zoom', zoomed);
        map.on('moveend', refresh);
        return () => {
            map.off('move', move);
            map.off('zoom', zoomed);
            map.off('moveend', refresh);
            // A load in flight starts no more requests and draws nothing.
            refreshes++;
            wanted = new Set();
            root.remove();
        };
    });

    $effect(() => {
        void [quiet, highlight, skipped];
        untrack(() => {
            trees = {};
            render();
        });
    });
    $effect(() => { void [kinds, highlight, level]; untrack(refresh); });
    $effect(() => { if (ready) untrack(installNames); });
</script>

<div class="place-marks" class:still bind:this={root} role="group" aria-label="Places on the map"
    onfocusin={event => focused = (event.target as HTMLElement).dataset.id ?? ''}>
    {#each shown as mark (mark.key)}
        {#if mark.disc}
            {@const { category, places } = mark.icons[0]}
            {@const id = `${mark.key}/0`}
            <button type="button" class="disc" data-id={id} tabindex={!still && id === stop ? 0 : -1} aria-label={label(places, category)}
                {@attach track(mark)} transition:slide|global={mark}>
                <PlaceDisc icon={placeCategories[category].icon} count={places.length} />
            </button>
        {:else}
            <div class="row" style:width={`${Math.min(mark.icons.length, PER_LINE) * CELL}px`} {@attach track(mark)} transition:slide|global={mark}>
                {#each mark.icons as { category, places }, index (category)}
                    {@const id = `${mark.key}/${index}`}
                    <button type="button" class:under={under.has(id)} data-id={id} tabindex={!still && id === stop ? 0 : -1} aria-label={label(places, category)}>
                        <span class="mark"><svg viewBox="0 0 24 24" width="15" height="15" aria-hidden="true"><path d={placeCategories[category].icon} /></svg></span>
                    </button>
                {/each}
            </div>
        {/if}
    {/each}
</div>

<style>
    .place-marks {
        /* `clip`, unlike `hidden`, makes no scroll container: a focus or a script cannot scroll the marks off their places. */
        position: absolute; inset: 0; isolation: isolate; overflow: clip; pointer-events: none;
    }
    button { padding: 0; border: 0; background: none; font: inherit; cursor: pointer; pointer-events: auto; -webkit-tap-highlight-color: transparent; }
    .still button { pointer-events: none; }
    button:focus { outline: none; }
    svg { display: block; fill: none; stroke: currentColor; stroke-linecap: round; stroke-linejoin: round; }

    /* A row: lines of up to four marks, the block and a shorter last line centred on the point. A mark of a quiet kind is
       white with an ink outline, the size of `CELL` of `place-groups.ts` less 2 px. */
    .row { position: absolute; left: 0; top: 0; display: flex; flex-wrap: wrap; justify-content: center; }
    .row button { display: grid; place-items: center; width: 28px; height: 28px; transition: opacity var(--tint) var(--arrive), visibility var(--tint); }
    /* An icon under a disc keeps its place in the row and takes no click: its places are reached with more zoom. */
    .row button.under { opacity: 0; visibility: hidden; }
    .mark {
        display: grid; place-items: center; box-sizing: border-box; width: 26px; height: 26px; border: 1px solid var(--ink); border-radius: 50%;
        background: var(--key); color: var(--ink); transition: transform var(--tint) var(--arrive);
    }
    .mark svg { stroke-width: 1.9; }
    .row button:active .mark { transform: scale(.95); }
    .row button:focus-visible .mark, .disc:focus-visible :global(.place-disc) { outline: 2px solid var(--ink); outline-offset: 2px; }

    /* A disc of the highlighted kind draws over the rows. */
    .disc { position: absolute; left: 0; top: 0; z-index: 1; }
    .disc:active :global(.place-disc) { transform: scale(.95); }

    @media (hover: hover) and (pointer: fine) {
        .row button:hover .mark { transform: scale(1.1); }
        .row button:hover:active .mark { transform: scale(.95); }
    }
    @media (prefers-reduced-motion: reduce) {
        .mark { transform: none !important; }
    }
</style>
