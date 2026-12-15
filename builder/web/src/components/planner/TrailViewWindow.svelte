<script module lang="ts">
    import type { Coordinate } from '../../lib/planner/geo';
    import type { Profile } from '../../lib/trailview/route/profile';

    /** A route of the routes mode, with the heights along it and the credit of its source. */
    export type TrailViewRoute = { id: string; line: Coordinate[]; profile?: Profile; colour: string; credit?: string };

    /** The window grows from the binoculars in GROW_MS. While the view loads, the needle turns as the device's does,
     * at SPIN degrees a second. When the view has settled, the heading catches the needle as north catches the needle
     * of a compass: it runs on to the heading, LEAD degrees at least, and gathers speed evenly up to CATCH. There the
     * caption names the direction, and the needle swings past the heading and back, once in SWING_MS and each time
     * less far, for WOBBLE_MS. The cover starts fading REST_MS after the caption appears, while the needle settles.
     * The swing has a keyframe every FRAME_MS, a frame of a fast screen. */
    const GROW_MS = 420, SPIN = 240, LEAD = 90, CATCH = 960, SWING_MS = 300, WOBBLE_MS = 750, REST_MS = 150, FRAME_MS = 8;

    /** The needle's way once the heading catches it at `from` degrees: `angle(ms)` runs to the heading in `run` ms
     * with an even pull, then swings about it and dies away until `duration`. No token curve draws this: the speed
     * has no step from the spin to the rest. */
    export function caught(from: number, heading: number) {
        const ahead = ((heading - from - LEAD) % 360 + 360) % 360 + LEAD, run = ahead / (SPIN + CATCH) * 2000;
        return { run, duration: run + WOBBLE_MS, angle: (ms: number) => {
            const swung = ms - run;
            if (swung < 0) return from + (SPIN + (CATCH - SPIN) * ms / run / 2) * ms / 1000;
            return from + ahead + CATCH * SWING_MS / 2000 / Math.PI * (1 - swung / WOBBLE_MS) ** 2 * Math.sin(swung / SWING_MS * 2 * Math.PI);
        } };
    }
</script>

<script lang="ts">
    import { onMount, untrack, type Snippet } from 'svelte';
    import Segmented from '../../lib/ui/Segmented.svelte';
    import Icon from '../../lib/ui/Icon.svelte';
    import { curve, speed, still } from '../../lib/ui/motion';
    import TrailViewConditions from './TrailViewConditions.svelte';
    import TrailViewMiniMap from './TrailViewMiniMap.svelte';
    import TrailViewNeedle from './TrailViewNeedle.svelte';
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

    const DIRECTIONS = ['north', 'north-east', 'east', 'south-east', 'south', 'south-west', 'west', 'north-west'];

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
    let needle: HTMLElement;
    // The needle's animation: its spin while the view loads, then its swing to the heading.
    let turning: Animation | undefined;
    let rest: ReturnType<typeof setTimeout> | undefined;
    let failure = $state('');
    // The heading of the view once it has settled, which the caption names; then the cover goes.
    let settled = $state<number>();
    let shown = $state(false);
    const fail = (text: string) => {
        failure = text;
        turning?.pause();
    };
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
    const miniRoutes = $derived(routes ?? (near && hasRoute && routeShown ? [{ line, colours: near.overlay.colours[look] }] : []));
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
            engine?.showRoutes(routes.map(route => ({ line: route.line, profile: route.profile, colours: route.line.slice(1).map(() => route.colour) })));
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

    const wait = (ms: number) => new Promise(resolve => rest = setTimeout(resolve, ms));

    /** The caption names the heading when the needle reaches it. With reduced motion that happens at once. */
    async function swing(heading: number) {
        const { run, duration, angle } = caught((Number(turning?.currentTime) || 0) * SPIN / 1000 % 360, heading);
        // A spin that is cancelled never finishes: nothing may wait for it.
        turning?.cancel();
        turning = undefined;
        const turn = (angle: number) => `rotate(${angle}deg)`;
        if (still()) needle.style.transform = turn(heading);
        else {
            const frames = Math.ceil(duration / FRAME_MS);
            turning = needle.animate({ transform: Array.from({ length: frames + 1 }, (_, i) => turn(angle(i / frames * duration))) }, { duration, fill: 'forwards' });
            await Promise.race([wait(run), turning.finished]);
        }
        settled = heading;
        await wait(REST_MS);
        shown = true;
    }

    onMount(() => {
        dialog.showModal();
        // Only the transform animates: a new canvas size makes the engine's render targets again and restarts its frame history.
        const box = dialog.getBoundingClientRect();
        dialog.style.transformOrigin = `${props.origin[0] - box.left}px ${props.origin[1] - box.top}px`;
        dialog.animate(still() ? [{ opacity: 0 }, { opacity: 1 }] : [{ transform: 'scale(0.04)' }, { transform: 'none' }],
            { duration: still() ? speed.tint : GROW_MS, easing: curve(dialog, '--arrive') });
        if (!still()) turning = needle.animate([{ transform: 'rotate(0deg)' }, { transform: 'rotate(360deg)' }], { duration: 360_000 / SPIN, iterations: Infinity });

        const abort = new AbortController();
        let stop: (() => void) | undefined;
        (async () => {
            const chunk = await loadTrailView();
            if (abort.signal.aborted) return;
            const start = opened.routes ? opened.view : { ...defaultView([opened.at[0], opened.at[1], opened.at[0], opened.at[1]]), heading: FIRST_HEADING };
            const started = await chunk.startTrailView(canvas, config, start, near, abort.signal, pointer);
            if (!started) {
                fail('gpu' in navigator ? 'TrailView cannot use the graphics card of this device.'
                    : 'TrailView needs WebGPU. Open the planner in a current version of Chrome, Edge or Safari.');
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
            if (await chunk.viewSettled(started, abort.signal)) await swing(started.view.heading);
            else if (!abort.signal.aborted) fail('TrailView could not load this place. Close the window and try again.');
        })().catch((error: unknown) => {
            // A close cancels the swing, which rejects its `finished`.
            if (abort.signal.aborted) return;
            console.error('TrailView:', error);
            fail('TrailView could not start. Close it and try again.');
        });
        // Nothing of the window outlives it: an animation that runs holds its element.
        return () => {
            abort.abort();
            turning?.cancel();
            clearTimeout(rest);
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
    <!-- The device's wait: the needle turns while the view loads, swings to where the view looks, and stops where
         it is when TrailView cannot start. -->
    <div class="cover" class:gone={shown && !failure}>
        <!-- The needle turns in a box of its own, so that the compositor turns it while the engine holds the page. -->
        <div class="dial" aria-hidden="true">
            <svg viewBox="-66 -66 132 132"><circle r="56" /><path d="M0-56v8M0 56v-8M-56 0h8M56 0h-8" /></svg>
            <div class="needle" bind:this={needle}><svg viewBox="-66 -66 132 132"><TrailViewNeedle length={42} width={10} hub={6} /></svg></div>
        </div>
        {#if failure}<p class="obc-line obc-warn" role="alert"><Icon name="warning" />{failure}</p>
        {:else}<p class="caption" role="status">{settled === undefined ? 'Loading the view' : `Looking ${DIRECTIONS[Math.round((settled % 360 + 360) % 360 / 45) % 8]}`}</p>{/if}
    </div>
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
    /* The cover takes the pointer while it shows: a look around under it would turn the view the rider has not seen. */
    .cover {
        position: absolute;
        inset: 0;
        display: grid;
        place-content: center;
        justify-items: center;
        gap: 10px;
        padding: 24px;
        background: var(--parchment-2);
        --fade: 400ms;
        transition: opacity var(--fade) var(--arrive), visibility 0s var(--fade);
    }
    /* Hidden once faded, so that its caption leaves the accessibility tree. */
    .cover.gone {
        opacity: 0;
        visibility: hidden;
        pointer-events: none;
    }
    @media (prefers-reduced-motion: reduce) {
        .cover { --fade: var(--tint); }
    }
    .dial {
        position: relative;
        width: 132px;
        height: 132px;
    }
    .dial svg,
    .needle {
        position: absolute;
        inset: 0;
    }
    .cover circle,
    .cover path {
        fill: none;
        stroke: var(--line-strong);
        stroke-width: 1.5;
    }
    .caption {
        margin: 0;
        font: 700 14px var(--mono);
        text-align: center;
    }
    .cover .obc-line {
        max-width: 400px;
        margin: 0;
    }
    .close {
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
