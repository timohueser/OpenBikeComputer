<script module lang="ts">
    /** While the view loads, the needle turns as the device's does,
     * at SPIN degrees a second. When the view has settled, the heading catches the needle as north catches the needle
     * of a compass: it runs on to the heading, LEAD degrees at least, and gathers speed evenly up to CATCH. There the
     * caption names the direction, and the needle swings past the heading and back, once in SWING_MS and each time
     * less far, for WOBBLE_MS. The cover starts fading REST_MS after the caption appears, while the needle settles.
     * The swing has a keyframe every FRAME_MS, a frame of a fast screen. */
    const SPIN = 240, LEAD = 90, CATCH = 960, SWING_MS = 300, WOBBLE_MS = 750, REST_MS = 150, FRAME_MS = 8;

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
    import { onMount } from 'svelte';
    import { fade } from 'svelte/transition';
    import { speed, still } from '../../lib/ui/motion';
    import Icon from '../../lib/ui/Icon.svelte';
    import TrailViewNeedle from './TrailViewNeedle.svelte';
    import TrailViewRidges from './TrailViewRidges.svelte';

    let { failure = '', standalone = false }: { failure?: string; standalone?: boolean } = $props();

    const DIRECTIONS = ['north', 'north-east', 'east', 'south-east', 'south', 'south-west', 'west', 'north-west'];

    let needle: HTMLElement;
    // The needle's animation: its spin while the view loads, then its swing to the heading.
    let turning: Animation | undefined;
    let rest: ReturnType<typeof setTimeout> | undefined;
    const key = 'trailview-shaders', version = import.meta.env.VITE_TRAILVIEW_SHADERS;
    function needsSetup() {
        try { return localStorage.getItem(key) !== version; }
        catch { return true; }
    }

    let setup = $state(needsSetup()), leaving = $state(false);
    const landscape = $derived(setup && !leaving && !failure);
    // The heading of the view once it has settled, which the caption names; then the cover goes.
    let settled = $state<number>();
    let shown = $state(false);

    // A browser can evict its pipeline cache independently of local storage.
    // Time only pending pipeline batches. Tile downloads and the gap between batches can also take seconds.
    const timers = new Set<ReturnType<typeof setTimeout>>();
    export function compiling(batch: Promise<unknown>) {
        if (setup) return;
        const timer = setTimeout(() => setup = true, 1000);
        timers.add(timer);
        const done = () => { clearTimeout(timer); timers.delete(timer); };
        batch.then(done, done);
    }

    // The share of the pipelines that are compiled.
    let share = $state(0);
    export function compiled(next: number) { share = next; }

    $effect(() => {
        if (failure) turning?.pause();
    });

    onMount(() => {
        if (!still()) turning = needle.animate([{ transform: 'rotate(0deg)' }, { transform: 'rotate(360deg)' }], { duration: 360_000 / SPIN, iterations: Infinity });
        return () => {
            turning?.cancel();
            clearTimeout(rest);
            for (const timer of timers) clearTimeout(timer);
        };
    });

    const wait = (ms: number) => new Promise(resolve => rest = setTimeout(resolve, ms));

    /** The caption names the heading when the needle reaches it. With reduced motion that happens at once. */
    export async function swing(heading: number) {
        if (setup) {
            try { localStorage.setItem(key, version); } catch { /* Storage is optional. */ }
            leaving = true;
            if (!still()) await wait(speed.unfold);
        }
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
</script>

<div class="cover" class:standalone class:loading={!failure} class:gone={shown && !failure} class:setup={landscape}>
    <div class="dial">
        <svg class="rim" aria-hidden="true" viewBox="-66 -66 132 132"><circle r="56" /><path d="M0-56v8M0 56v-8M-56 0h8M56 0h-8" /></svg>
        <div class="needle" aria-hidden="true" bind:this={needle}><svg viewBox="-66 -66 132 132"><TrailViewNeedle length={42} width={10} hub={6} /></svg></div>
        {#if landscape}
            <div class="landscape" out:fade={{ duration: still() ? 0 : speed.unfold }}>
                <div aria-hidden="true"><TrailViewRidges /></div>
                <svg class="ring" viewBox="-66 -66 132 132" role="progressbar" aria-label="Setting up TrailView" aria-valuenow={Math.round(share * 100)}>
                    <circle r="61" /><circle class="done" r="61" pathLength="1" stroke-dasharray="{share} 1" transform="rotate(-90)" />
                </svg>
            </div>
        {/if}
    </div>
    {#if failure}
        <p class="obc-line obc-warn" role="alert"><Icon name="warning" />{failure}</p>
    {:else}
        <div role="status">
            {#if landscape}
                <div class="message" out:fade={{ duration: still() ? 0 : speed.unfold }}>
                    <strong>Setting up TrailView</strong>
                    <p>This can take a few minutes the first time or after an update. Later visits are faster.</p>
                </div>
            {:else if !setup || settled !== undefined}
                <p class="caption">{settled === undefined ? 'Loading the view' : `Looking ${DIRECTIONS[Math.round((settled % 360 + 360) % 360 / 45) % 8]}`}</p>
            {/if}
        </div>
    {/if}
</div>

<style>
    /* The cover takes the pointer while it shows: a look around under it would turn the view the rider has not seen. */
    .cover {
        position: absolute;
        inset: 0;
        display: grid;
        place-content: center;
        justify-items: center;
        gap: 10px;
        padding: 0 16px 76px;
        color: var(--ink);
        text-align: center;
        pointer-events: auto;
        background: var(--parchment-2);
        --fade: 400ms;
        transition: opacity var(--fade) var(--arrive), visibility 0s var(--fade);
    }
    /* Keep the controls under the cover, with Close and Credits above it. */
    .loading { z-index: 3; }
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
    .landscape,
    .dial svg,
    .needle {
        position: absolute;
        inset: 0;
    }
    .rim {
        fill: none;
        stroke: var(--line-strong);
        stroke-width: 1.5;
    }
    .ring {
        fill: none;
        stroke: var(--line);
        stroke-width: 5;
    }
    .done { stroke: var(--amber); }
    .standalone { position: fixed; }
    @media (prefers-reduced-motion: no-preference) {
        .rim { transition: opacity var(--unfold) var(--travel); }
        .done { transition: stroke-dasharray var(--unfold) var(--travel); }
        .needle { transition: opacity var(--open) var(--travel) var(--press); }
        .setup .needle { transition-delay: 0s; }
    }
    .setup .needle, .setup .rim { opacity: 0; }
    [role=status] {
        position: relative;
        width: min(33ch, calc(100vw - 32px));
        font: 450 16px/1.38 var(--sans);
        height: 24px;
    }
    .message { position: absolute; inset: 0; }
    strong { font: 700 18px/1.35 var(--mono); }
    .message p { margin: 9px 0 0; color: var(--ink-soft); text-wrap: balance; }
    .caption {
        margin: 0;
        font: 700 14px var(--mono);
        text-align: center;
    }
    .cover .obc-line {
        max-width: 400px;
        margin: 0;
    }
</style>
