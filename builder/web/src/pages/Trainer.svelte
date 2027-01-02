<!-- The ride on the trainer, in the whole window: the address names the copy of a route in the library of those rides. -->
<script lang="ts">
    import { tick, untrack } from 'svelte';
    import Credits from '../components/planner/Credits.svelte';
    import TrailViewConditions from '../components/planner/TrailViewConditions.svelte';
    import TrailViewCover from '../components/planner/TrailViewCover.svelte';
    import TrailViewMiniMap from '../components/planner/TrailViewMiniMap.svelte';
    import RidePanel from '../components/ride/RidePanel.svelte';
    import type { Library } from '../lib/library/store';
    import { config } from '../lib/planner/map-data';
    import { creditsWith } from '../lib/planner/map-setup';
    import { loadTrailView } from '../lib/planner/trailview';
    import { router } from '../lib/router.svelte';
    import { INDOOR, ROUTES } from '../lib/routes';
    import type { TrailView } from '../lib/trailview/engine';
    import type { landmarkNames } from '../lib/trailview/names';
    import { firstPlace, readPlan } from '../lib/trailview/ride/plan';
    import { RideSession } from '../lib/trailview/ride/session.svelte';
    import { defaultView, type View } from '../lib/trailview/view';
    import Icon from '../lib/ui/Icon.svelte';
    import { fresh } from './routes/fresh.svelte';

    let {}: { library: Library; active: boolean } = $props();

    let canvas: HTMLCanvasElement;
    /** A ride that goes to another place of the route gets a new cover while that place loads. */
    let covers = $state(0), cover = $state.raw<TrailViewCover>();
    let failure = $state(''), credits = $state(creditsWith([]));
    let session = $state.raw<RideSession>(), view = $state.raw<View>(), route = $state.raw<Awaited<ReturnType<typeof readPlan>>>();
    let engine: TrailView | undefined, names: ReturnType<typeof landmarkNames> | undefined;

    $effect(() => {
        const id = router.id ?? '', abort = new AbortController();
        untrack(() => start(id, abort.signal)).catch((error: unknown) => {
            if (abort.signal.aborted) return;
            console.error('Ride:', error);
            failure = 'The ride could not start. Reload the page and try again.';
        });
        return () => {
            session?.destroy();
            abort.abort();
            engine?.destroy();
            session = engine = names = route = view = undefined;
            failure = '';
        };
    });

    async function start(id: string, stop: AbortSignal) {
        // The engine and its device load while the router finds the line.
        const loading = loadTrailView().then(chunk => { void chunk.requestGpu().catch(() => {}); return chunk; });
        loading.catch(() => {});
        let plan: Awaited<ReturnType<typeof readPlan>>;
        try { plan = await readPlan(id, stop); } catch (error) {
            if (!stop.aborted) failure = error instanceof Error ? error.message : 'This route could not be read.';
            return;
        }
        stop.throwIfAborted();
        route = plan;
        const chunk = await loading, { at: [lon, lat] } = firstPlace(plan);
        stop.throwIfAborted();
        const started = await chunk.startTrailView(canvas, config, defaultView([lon, lat, lon, lat]), undefined, stop, {
            onhover: (x, y) => names?.controls.onhover?.(x, y), onclick: (x, y) => names?.controls.onclick?.(x, y), onCompile: batch => cover?.compiling(batch), onCompiled: share => cover?.compiled(share),
        });
        if (!started) {
            failure = 'gpu' in navigator ? 'The ride cannot use the graphics card of this device.' : 'The ride needs WebGPU. Open it in a current version of Chrome or Edge.';
            return;
        }
        if (stop.aborted) return started.destroy();
        engine = started;
        names = chunk.landmarkNames(canvas, config, stop);
        names.start(started);
        started.onView = next => { view = next; names?.moved(); };
        started.onAttribution = () => credits = creditsWith([...started.attribution]);
        started.onAttribution();
        const settle = async () => {
            const own = covers;
            session?.hold(true);
            const settled = await chunk.viewSettled(started, stop);
            if (own !== covers || stop.aborted) return;
            // A cover that a new one replaces rejects its swing.
            if (settled) await cover?.swing(started.view.heading).catch(() => {});
            else failure = 'TrailView could not load this place. Reload the page and try again.';
            session?.hold(false);
        };
        session = new RideSession(started, plan, () => {
            covers++;
            void tick().then(settle);
        });
        view = started.view;
        await settle();
    }

    /** Back never starts a ride again: the next page takes the place of this one. */
    function leave(see = false) {
        const kept = session?.kept;
        if (typeof kept !== 'object') return router.from ? history.back() : router.replace(INDOOR);
        fresh.add(kept.key);
        router.replace(see ? `${ROUTES.indoor}/${kept.key}` : INDOOR);
    }

    /** Escape ends the ride first. */
    function onkeydown(event: KeyboardEvent) {
        if (event.key !== 'Escape' || event.defaultPrevented) return;
        if (session?.on) void session.end();
        else leave();
    }

    /** A new date makes every ground page again: the card sets one at most every 300 ms. */
    function change(conditions: Partial<View>) {
        if (engine) engine.view = { ...engine.view, ...conditions };
    }
</script>

<svelte:window {onkeydown} />

<!-- The wheel would zoom the view: here it does nothing. -->
<div class="trainer" onwheelcapture={event => { if (event.target === canvas) { event.preventDefault(); event.stopPropagation(); } }}>
    <h1 class="visually-hidden">{route?.name ?? 'Ride indoors'}</h1>
    <canvas bind:this={canvas} tabindex="-1"></canvas>
    {#key covers}<TrailViewCover bind:this={cover} {failure} />{/key}
    {#if session && route && view && !failure}
        <TrailViewMiniMap lat={view.lat} lon={view.lon} heading={view.heading} routes={[{ line: route.line, colours: route.colours }]} />
        <TrailViewConditions {view} onChange={change} onOverlays={options => names?.set(options)} />
        <RidePanel {session} onLeave={leave} />
    {/if}
    {#if session?.on}<button type="button" class="leave obc-key" onclick={() => session?.end()}>End ride</button>
    {:else}<button type="button" class="leave obc-key obc-square" aria-label="Leave the ride" title="Leave the ride" onclick={() => leave()}><Icon name="close" /></button>{/if}
    <Credits {credits} />
</div>

<style>
    .trainer {
        --strip-height: 146px;
        position: fixed;
        inset: 0;
        overflow: hidden;
        background: var(--parchment-2);
        font-family: var(--sans);
    }
    canvas {
        display: block;
        width: 100%;
        height: 100%;
        outline: none;
        touch-action: none;
        cursor: grab;
    }
    .leave {
        z-index: 3;
        position: absolute;
        top: max(12px, env(safe-area-inset-top));
        right: max(12px, env(safe-area-inset-right));
    }
</style>
