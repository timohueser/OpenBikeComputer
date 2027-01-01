<script lang="ts">
    import { gradeBand, gradeBands } from '../../lib/planner/grade-data';
    import { appearance } from '../../lib/theme.svelte';
    import type { Stretch } from '../../lib/trailview/ride/intervals';
    import type { RideLine } from '../../lib/trailview/ride/ride';
    import { zoneColour } from './workout';

    /** The next kilometres of the road in the colours of its grade, with the rider on it, and the parts of the workout under it. */
    let { route, metres, stretches }: { route: RideLine; metres: number; stretches: readonly Stretch[] } = $props();

    /** Metres: what shows, how much of it is behind the rider, and the lowest height of the plot, so that a flat road looks flat. */
    const SPAN_M = 3000, BEHIND_M = 200, FLAT_M = 70;
    /** The plot takes its heights at fixed places on the route: they keep their shape while the road moves by. */
    const STEP_M = 25;
    const heights = $derived(Array.from({ length: Math.ceil(route.length / STEP_M) + 1 }, (_, i) => route.shownHeight(i * STEP_M)));
    const bands = $derived(heights.map((_, i) => gradeBand(route.grade((i + 0.5) * STEP_M))));

    const from = $derived(metres - BEHIND_M);
    const first = $derived(Math.max(0, Math.floor(from / STEP_M))), last = $derived(Math.min(heights.length - 1, Math.ceil((from + SPAN_M) / STEP_M)));
    const scale = $derived.by(() => {
        const shown = heights.slice(first, last + 1), low = Math.min(...shown), high = Math.max(...shown, low + FLAT_M);
        return (height: number) => 92 - (height - low) / (high - low) * 84;
    });
    const point = (i: number) => `${i * STEP_M} ${scale(heights[i]).toFixed(1)}`;
    /** One shape for each run of edges in one colour, so that no seam shows between its edges. */
    const runs = $derived.by(() => {
        const found: { band: number; path: string }[] = [];
        for (let i = first; i < last;) {
            let end = i + 1;
            while (end < last && bands[end] === bands[i]) end++;
            const tops = Array.from({ length: end - i + 1 }, (_, k) => point(i + k));
            found.push({ band: bands[i], path: `M${i * STEP_M} 100L${tops.join('L')}L${end * STEP_M} 100Z` });
            i = end;
        }
        return found;
    });
    const line = $derived(`M${Array.from({ length: last - first + 1 }, (_, k) => point(first + k)).join('L')}`);
    const share = (at: number) => Math.max(0, Math.min(100, (at - from) / SPAN_M * 100));
    const shown = $derived(stretches.filter(stretch => stretch.to > from && stretch.from < from + SPAN_M));
</script>

<div class="road" role="img" aria-label="The road ahead">
    <div class="plot">
        <svg viewBox={`${from} 0 ${SPAN_M} 100`} preserveAspectRatio="none">
            {#each runs as { band, path }, i (i)}<path d={path} fill={gradeBands[band][appearance.dark ? 'dark' : 'color']} />{/each}
            <path class="line" d={line} />
        </svg>
        <b style:left={`${share(metres)}%`} style:top={`${scale(route.shownHeight(metres))}%`}></b>
    </div>
    <!-- A lane of their own under the road: the colour of a zone never touches the colours of the grade. -->
    {#if stretches.length}<div class="lane">{#each shown as { part, effort, from, to } (part)}<i style:left={`${share(from)}%`} style:right={`${100 - share(to)}%`} style:background={zoneColour(effort)}></i>{/each}</div>{/if}
</div>

<style>
    .road {
        display: flex;
        flex: 1;
        flex-direction: column;
        min-height: 0;
    }
    .plot {
        position: relative;
        flex: 1;
        min-height: 0;
        border-bottom: 1.5px solid var(--ink);
    }
    .lane {
        position: relative;
        flex: none;
        height: 8px;
        overflow: hidden;
    }
    svg {
        position: absolute;
        inset: 0;
        width: 100%;
        height: 100%;
    }
    .line {
        fill: none;
        stroke: var(--ink);
        stroke-width: 2;
        stroke-linejoin: round;
        vector-effect: non-scaling-stroke;
    }
    i {
        position: absolute;
        inset-block: 0;
        box-sizing: border-box;
        border: 1.5px solid var(--ink);
        border-top: 0;
        border-radius: 0 0 2px 2px;
    }
    b {
        position: absolute;
        box-sizing: border-box;
        width: 15px;
        height: 15px;
        margin: -8px;
        border: 2px solid var(--ink);
        border-radius: 50%;
        background: var(--amber);
    }
</style>
