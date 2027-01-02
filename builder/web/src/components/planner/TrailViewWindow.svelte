<script module lang="ts">
    import type { Coordinate } from '../../lib/planner/geo';
    import type { Profile } from '../../lib/trailview/route/profile';

    /** A route of the routes mode, with the heights along it and the credit of its source. `colours` has a colour for each
     * edge in place of `colour`. */
    export type TrailViewRoute = { id: string; line: Coordinate[]; profile?: Profile; colour: string; colours?: readonly string[]; credit?: string };

    const GROW_MS = 420;
</script>

<script lang="ts">
    import { onMount, untrack, type Snippet } from 'svelte';
    import Segmented from '../../lib/ui/Segmented.svelte';
    import Icon from '../../lib/ui/Icon.svelte';
    import { curve, speed, still } from '../../lib/ui/motion';
    import TrailViewConditions from './TrailViewConditions.svelte';
    import TrailViewMiniMap from './TrailViewMiniMap.svelte';
    import TrailViewCover from './TrailViewCover.svelte';
    import TrailViewProfile from './TrailViewProfile.svelte';
    import { config } from '../../lib/planner/map-data';
    import { creditsWith } from '../../lib/planner/map-setup';
    import { recordCredits } from '../../lib/planner/signed-routes';
    import Credits from './Credits.svelte';
    import { coordinateAt, cumulative } from '../../lib/planner/geo';
    import { FIRST_HEADING, loadTrailView } from '../../lib/planner/trailview';
    import type { Near } from '../../lib/planner/trailview-first';
    import { nightBadge, type RouteLook } from '../../lib/planner/trailview-route';
    import { sampleIndex } from '../../lib/planner/profile-data';
    import type { landmarkNames } from '../../lib/trailview/names';
    import type { TrailView } from '../../lib/trailview/engine';
    import { defaultView, formatView, type View } from '../../lib/trailview/view';

    type None<T> = { [K in keyof T]?: undefined };
    type Drop = { at: Coordinate; near: Near };
    type Routes = {
        routes: TrailViewRoute[];
        /** The first view. */
        view: View;
        /** The id of the route that is bold while the pointer is on no route. */
        selected?: string;
        /** The id of the route under a click, or undefined after a click where no route is. */
        onselect?: (id: string | undefined) => void;
        /** Shows at the bottom of the window, over the view or its notice. It gets a function that moves the focus to
         * the view: a card that closes itself calls it first, because its close button goes with it. */
        card?: Snippet<[() => void]>;
    };
    // The window has two modes: a drop at `at` with the plan's data `near`, or `routes` from the first `view`.
    let props: {
        /** The viewport point that the window grows from. */
        origin: [number, number];
        onClose: () => void;
    } & ((Drop & None<Routes>) | (Routes & None<Drop>)) = $props();

    let dialog: HTMLDialogElement;
    let canvas: HTMLCanvasElement;
    let cover: TrailViewCover;
    let failure = $state('');
    // A look-around drag that ends over the margin clicks the dialog too: only a press on the backdrop closes it.
    let pressedBackdrop = false;
    let engine: TrailView | undefined;
    let names: ReturnType<typeof landmarkNames> | undefined;
    let view = $state<View>();
    // The window keeps what it opens with: route number i + 1 of the engine is routes[i].
    const opened = untrack(() => ({ ...props })), { near, routes } = opened;
    const routeCredits = recordCredits(routes ?? []);
    let credits = $state(creditsWith(routeCredits));
    // The plan's route draws on the terrain in the colours of its days or its grade, with a pin at
    // each night and a marker at the point of the profile under the pointer, until the rider hides it.
    const hasRoute = !!near && near.route.length > 1;
    const line = [...near?.route ?? []];
    let routeShown = $state(true), look = $state<RouteLook>('day'), position = $state<number | null>(null);
    const nightPins = near?.overlay.nights.map(night => ({ coordinate: night.coordinate, colour: night.color, badge: nightBadge(night) })) ?? [];
    const miniRoutes = $derived(routes?.map(({ line, colour, colours }) => colours ? { line, colours } : { line, colour }) ?? (near && hasRoute && routeShown ? [{ line, colours: near.overlay.colours[look] }] : []));
    // The route under the pointer is bold; with none, the selected route.
    let hovered: number | null = null, bolded: number | null | undefined;
    const bold = () => {
        if (!routes || !engine) return;
        const number = hovered ?? (routes.findIndex(route => route.id === props.selected) + 1 || null);
        if (number === bolded) return;
        bolded = number;
        engine.boldRoute(number);
    };
    $effect(() => {
        void props.selected;
        untrack(bold);
    });
    const pointer = {
        onhover: (x: number, y: number) => {
            if (routes) { hovered = engine?.routeAt(x, y) ?? null; bold(); }
            names?.controls.onhover?.(x, y);
        },
        onclick: (x: number, y: number) => {
            const number = routes && engine?.routeAt(x, y);
            if (routes) props.onselect?.(number ? routes[number - 1].id : undefined);
            if (!number) names?.controls.onclick?.(x, y);
        },
    };
    const drawRoute = () => {
        if (routes) {
            engine?.showRoutes(routes.map(route => ({ line: route.line, profile: route.profile, colours: route.colours ?? route.line.slice(1).map(() => route.colour) })));
            bolded = undefined;
            bold();
            return;
        }
        if (!near) return;
        engine?.showRoutes(routeShown ? [{ line: near.route, colours: near.overlay.colours[look] }] : []);
        engine?.showPins(routeShown && hasRoute ? nightPins : []);
        drawMarker();
    };
    // The marker takes the colour of the edge it stands on.
    const drawMarker = () => {
        if (!near) return;
        const colours = near.overlay.colours[look], edge = Math.max(sampleIndex(near.overlay.profile, position ?? 0) - 1, 0);
        engine?.showMarker(!routeShown || position === null ? null : coordinateAt(line, position), colours[Math.min(edge, colours.length - 1)]);
    };

    onMount(() => {
        dialog.showModal();
        // Only the transform animates: a new canvas size makes the engine's render targets again and restarts its frame history.
        const box = dialog.getBoundingClientRect();
        dialog.style.transformOrigin = `${props.origin[0] - box.left}px ${props.origin[1] - box.top}px`;
        dialog.animate(still() ? [{ opacity: 0 }, { opacity: 1 }] : [{ transform: 'scale(0.04)' }, { transform: 'none' }],
            { duration: still() ? speed.tint : GROW_MS, easing: curve(dialog, '--arrive') });

        const abort = new AbortController();
        let stop: (() => void) | undefined;
        (async () => {
            const chunk = await loadTrailView();
            if (abort.signal.aborted) return;
            const start = opened.routes ? opened.view : { ...defaultView([opened.at[0], opened.at[1], opened.at[0], opened.at[1]]), heading: FIRST_HEADING };
            const started = await chunk.startTrailView(canvas, config, start, near, abort.signal, { ...pointer, onCompile: cover.compiling, onCompiled: cover.compiled });
            if (!started) {
                failure = 'gpu' in navigator ? 'TrailView cannot use the graphics card of this device.'
                    : 'TrailView needs WebGPU. Open the planner in a current version of Chrome, Edge or Safari.';
                return;
            }
            stop = () => {
                engine = view = undefined;
                started.destroy();
            };
            if (abort.signal.aborted) return stop();
            engine = started;
            names = chunk.landmarkNames(canvas, config, abort.signal);
            names.start(started);
            drawRoute();
            view = started.view;
            started.onView = next => { view = next; names?.moved(); };
            started.onAttribution = () => credits = creditsWith([...started.attribution, ...routeCredits]);
            started.onAttribution();
            if (await chunk.viewSettled(started, abort.signal)) await cover.swing(started.view.heading);
            else if (!abort.signal.aborted) failure = 'TrailView could not load this place. Close the window and try again.';
        })().catch((error: unknown) => {
            // A close cancels the swing, which rejects its `finished`.
            if (abort.signal.aborted) return;
            console.error('TrailView:', error);
            failure = 'TrailView could not start. Close it and try again.';
        });
        return () => {
            abort.abort();
            stop?.();
        };
    });

    /** A new date rebuilds every ground page: the card sets one at most every 300 ms. */
    function change(conditions: Partial<View>) {
        if (!engine) return;
        engine.view = { ...engine.view, ...conditions };
        view = engine.view;
    }
</script>

<!-- A click on the backdrop lands on the dialog itself; its content fills it. Esc closes a modal dialog by itself.
     Esc and the Ctrl and Cmd shortcuts stop at the window: the planner below reads them on `window`, the engine reads none of them. -->
<dialog bind:this={dialog} class="window obc-float" aria-label="TrailView" onclose={props.onClose}
    onpointerdown={event => pressedBackdrop = event.target === dialog}
    onclick={event => {
        if (pressedBackdrop && event.target === dialog) dialog.close();
    }}
    onkeydown={event => { if (event.key === 'Escape' || event.ctrlKey || event.metaKey) event.stopPropagation(); }}
    oncopy={event => {
        // Ctrl+C copies the view as the TrailView page's query string, which that page takes with Ctrl+V.
        if (!engine || getSelection()?.toString()) return;
        event.clipboardData?.setData('text/plain', formatView(engine.view));
        event.preventDefault();
    }}>
    <!-- Focusable, so that after a click on the view the keys still pass through the dialog. -->
    <canvas bind:this={canvas} tabindex="-1" onpointerleave={() => { if (routes) { hovered = null; bold(); } }}></canvas>
    <TrailViewCover bind:this={cover} {failure} />
    {#if !failure && view}
        <TrailViewMiniMap lat={view.lat} lon={view.lon} heading={view.heading} routes={miniRoutes} />
        <TrailViewConditions {view} onChange={change} onOverlays={options => names?.set(options)} />
        {#if hasRoute && near}
            <TrailViewProfile profile={near.overlay.profile} colours={near.overlay.colours[look]} total={cumulative(line).at(-1) ?? 0}
                onHover={progress => { position = progress; drawMarker(); }}>
                {@const visibility = routeShown ? 'Hide route' : 'Show route'}
                <button type="button" class="obc-key obc-small obc-square" aria-label={visibility} title={visibility} aria-pressed={routeShown}
                    onclick={() => { routeShown = !routeShown; position = null; drawRoute(); }}>
                    {#if routeShown}<Icon name="eye" />
                    {:else}<Icon path="M3 3l18 18M10 5.2c7-1.6 12 6.8 12 6.8s-1 1.8-3 3.6M6 7C3.5 9.2 2 12 2 12s4 7 10 7a10 10 0 0 0 5-1.5M9 10a3 3 0 0 0 5 4" />{/if}
                </button>
                <Segmented compact label="Route colour" value={look} onChange={value => { look = value; drawRoute(); }}
                    options={[{ value: 'day', label: near.overlay.nights.length ? 'Day' : 'Solid' }, { value: 'grade', label: 'Grade' }]} />
            </TrailViewProfile>
        {/if}
    {/if}
    {#if props.card}<div class="card">{@render props.card(() => canvas.focus())}</div>{/if}
    <button type="button" class="close obc-key obc-square" aria-label="Close TrailView" onclick={() => dialog.close()}><Icon name="close" /></button>
    <Credits {credits} />
</dialog>

<style>
    .window {
        --strip-height: 130px;
        position: fixed;
        inset: 32px;
        width: auto;
        height: auto;
        max-width: none;
        max-height: none;
        margin: 0;
        padding: 0;
        overflow: hidden;
        font-family: var(--sans);
    }
    .window::backdrop {
        background: var(--dim);
        animation: fade var(--open) var(--arrive);
    }
    @keyframes fade {
        from { opacity: 0; }
    }
    @media (max-width: 760px) {
        .window {
            --strip-height: 100px;
            inset: 0;
            border: 0;
            border-radius: 0;
        }
    }
    canvas {
        display: block;
        width: 100%;
        height: 100%;
        outline: none;
        touch-action: none;
        cursor: grab;
    }
    .close {
        z-index: 3;
        position: absolute;
        top: max(12px, env(safe-area-inset-top));
        right: max(12px, env(safe-area-inset-right));
    }
    /* The card takes the place of the profile: right of the small map, left of the credits. */
    .card {
        position: absolute;
        left: calc(max(12px, env(safe-area-inset-left)) + 182px);
        right: calc(max(12px, env(safe-area-inset-right)) + 44px);
        bottom: max(12px, env(safe-area-inset-bottom));
    }
    @media (max-width: 640px) {
        .card {
            left: max(12px, env(safe-area-inset-left));
            right: max(12px, env(safe-area-inset-right));
            bottom: calc(max(12px, env(safe-area-inset-bottom)) + 112px);
            /* The room between the controls at the top and the small map: a long text scrolls inside the card. */
            --card-height: calc(100dvh - 196px - env(safe-area-inset-top) - env(safe-area-inset-bottom));
        }
    }
</style>
