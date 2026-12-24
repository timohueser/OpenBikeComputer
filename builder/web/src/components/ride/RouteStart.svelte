<script lang="ts">
    import { formatAlong } from '../../lib/settings/format';
    import type { RideSession } from '../../lib/trailview/ride/session.svelte';

    /** The heights of the whole route, and the place on it where the ride begins, which the rider moves. */
    let { session }: { session: RideSession } = $props();

    /** The heights of the plot, and its lowest height in metres, so that a flat road looks flat. */
    const POINTS = 240, FLAT_M = 60;
    /** The rider moves the start by this, in metres. */
    const STEP_M = 100;
    /** Two starts nearer than this are one, in metres. */
    const SAME_M = 50;

    const route = $derived(session.route), left = $derived(session.left);
    const last = $derived(Math.max(0, route.length - STEP_M));
    /** The view goes to a new start when the rider lets go of it. */
    let moved = $state<number>();
    const from = $derived(moved ?? session.from), share = $derived(from / route.length * 100);
    const heights = $derived.by(() => {
        let last = route.height(0) ?? 0;
        return Array.from({ length: POINTS + 1 }, (_, i) => last = route.height(i / POINTS * route.length) ?? last);
    });
    const scale = $derived.by(() => {
        const low = Math.min(...heights), high = Math.max(...heights, low + Math.max(FLAT_M, route.length / 100));
        return (height: number) => 90 - (height - low) / (high - low) * 80;
    });
    const line = $derived(heights.map((height, i) => `${i} ${scale(height).toFixed(1)}`).join('L'));
    const near = (a: number, b: number) => Math.abs(a - b) < SAME_M;
    const places = $derived([{ label: 'the start', at: 0 }, ...left === undefined ? [] : [{ label: `where you stopped, ${formatAlong(left)}`, at: left }]]);
    const here = $derived(places.find(({ at }) => near(at, from))?.label ?? formatAlong(from));
    const go = (at: number) => {
        moved = undefined;
        session.place(at);
    };
</script>

<div class="start">
    <div class="plot">
        <svg viewBox={`0 0 ${POINTS} 100`} preserveAspectRatio="none" aria-hidden="true">
            <path class="ground" d={`M0 100L${line}L${POINTS} 100Z`} />
            <path class="ahead" style:clip-path={`inset(0 0 0 ${share}%)`} d={`M0 100L${line}L${POINTS} 100Z`} />
            <path class="line" d={`M${line}`} />
        </svg>
        <i style:left={`${share}%`} style:top={`${scale(route.height(from) ?? heights[0])}%`}></i>
        <input type="range" min="0" max={last} step={STEP_M} value={from} aria-label="Where to start" aria-valuetext={formatAlong(from)}
            oninput={event => moved = event.currentTarget.valueAsNumber} onchange={event => go(event.currentTarget.valueAsNumber)} />
        <b style:left={`${share}%`} style:top={`${scale(route.height(from) ?? heights[0])}%`}></b>
    </div>
    <p>
        <span>From {here}</span>
        {#each places.filter(({ at }) => !near(at, from)) as { label, at } (label)}<button type="button" class="obc-key obc-small obc-quiet" onclick={() => go(at)}>From {label}</button>{/each}
    </p>
</div>

<style>
    .start {
        display: flex;
        flex-direction: column;
        gap: 4px;
    }
    .plot {
        position: relative;
        height: 56px;
        border-bottom: 1.5px solid var(--ink);
    }
    svg {
        position: absolute;
        inset: 0;
        width: 100%;
        height: 100%;
    }
    path {
        vector-effect: non-scaling-stroke;
        stroke-linejoin: round;
    }
    .ground {
        fill: var(--tan-1);
    }
    .ahead {
        fill: var(--tan-2);
    }
    .line {
        fill: none;
        stroke: var(--ink);
        stroke-width: 2;
    }
    /* The middle of the thumb runs from end to end of the plot. */
    input {
        position: absolute;
        inset: -6px -10px;
        width: calc(100% + 20px);
        height: calc(100% + 12px);
        margin: 0;
        opacity: 0;
        cursor: ew-resize;
        appearance: none;
    }
    input::-webkit-slider-thumb {
        width: 20px;
        height: 68px;
        appearance: none;
    }
    input::-moz-range-thumb {
        width: 20px;
        height: 68px;
        border: 0;
    }
    /* The stem from the marker to the ground: the marker stands on the road and slides along it. */
    i {
        position: absolute;
        bottom: 0;
        width: 2px;
        margin-left: -1px;
        background: var(--ink);
        pointer-events: none;
    }
    b {
        position: absolute;
        box-sizing: border-box;
        width: 18px;
        height: 18px;
        margin: -9px;
        border: 2px solid var(--ink);
        border-radius: 50%;
        background: var(--amber);
        pointer-events: none;
        transition: scale var(--tint) var(--arrive);
    }
    .plot:hover b, input:active + b {
        scale: 1.2;
    }
    @media (prefers-reduced-motion: reduce) {
        b {
            transition: none;
        }
    }
    input:focus-visible + b {
        outline: 2px solid var(--ink);
        outline-offset: 2px;
    }
    p {
        display: flex;
        align-items: center;
        gap: 8px;
        min-height: 28px;
        margin: 0;
        font-size: 15px;
    }
    span {
        margin-right: auto;
    }
</style>
