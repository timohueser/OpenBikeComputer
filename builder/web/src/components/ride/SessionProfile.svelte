<script lang="ts">
    import Icon from '../../lib/ui/Icon.svelte';
    import { formatAlong, formatDistance } from '../../lib/settings/format';
    import { appearance } from '../../lib/theme.svelte';
    import type { RideSession } from '../../lib/trailview/ride/session.svelte';
    import { downhill, endsEarly, onZone, roundsText, wholeText } from './workout';

    /** The route from the start place to where the workout ends, with the hard stretches on it at their places. */
    let { session }: { session: RideSession } = $props();

    /** The lowest height of the plot in metres, so that a flat road looks flat, and the number of heights that it takes. */
    const FLAT_M = 60, POINTS = 160;
    /** The road runs between these percent of the plot from its top: the number of a stretch stands under the lowest road. */
    const HIGH = 8, LOW = 68;
    /** A stretch narrower than this share of the plot has no number. */
    const NUMBERED = 0.03;

    const route = $derived(session.route), from = $derived(session.from), stretches = $derived(session.stretches);
    const end = $derived(Math.max(from + 1, session.whole?.end ?? from)), length = $derived(end - from);
    const heights = $derived.by(() => {
        let last = route.height(from) ?? 0;
        return Array.from({ length: POINTS + 1 }, (_, i) => last = route.height(from + i / POINTS * length) ?? last);
    });
    const scale = $derived.by(() => {
        const low = Math.min(...heights), high = Math.max(...heights, low + Math.max(FLAT_M, length / 100));
        return (height: number) => LOW - (height - low) / (high - low) * (LOW - HIGH);
    });
    const top = (a: number, b: number) => {
        const first = Math.ceil((a - from) / length * POINTS), last = Math.floor((b - from) / length * POINTS), ends = (at: number) => `${at} ${scale(route.height(at) ?? heights[Math.round((at - from) / length * POINTS)]).toFixed(1)}`;
        return [ends(a), ...Array.from({ length: Math.max(0, last - first + 1) }, (_, k) => `${from + (first + k) / POINTS * length} ${scale(heights[first + k]).toFixed(1)}`), ends(b)].join('L');
    };
    const share = (at: number) => (at - from) / length * 100;
    const down = $derived(downhill(stretches, at => route.grade(at)));
    const early = $derived(endsEarly(stretches, session.workout.rounds, end, route.length));
</script>

<div class="profile">
    <div class="plot" role="img" aria-label={`The route of the workout with its ${stretches.length} hard stretches`}>
        <svg viewBox={`${from} 0 ${length} 100`} preserveAspectRatio="none">
            <path class="ground" d={`M${from} 100L${top(from, end)}L${end} 100Z`} />
            {#each stretches as stretch, i (i)}<path class="hard" d={`M${stretch.from} 100L${top(stretch.from, stretch.to)}L${stretch.to} 100Z`} fill={`var(--zone-${session.zone + 1})`} />{/each}
            <path class="line" d={`M${top(from, end)}`} />
        </svg>
        {#each stretches as stretch, i (i)}
            {#if (stretch.to - stretch.from) / length >= NUMBERED}<b style:left={`${share((stretch.from + stretch.to) / 2)}%`} style:color={onZone(session.zone, appearance.dark)}>{i + 1}</b>{/if}
        {/each}
    </div>
    <div class="ends">
        <span>{formatAlong(from)}</span>
        <strong>{wholeText(session.whole?.seconds ?? 0)}<i></i>{formatDistance(length)}</strong>
        <span>{formatAlong(end)}</span>
    </div>
    {#if down.length || early}
        <p><Icon name="warning" size={16} /><span>
            {#if down.length}{roundsText(down)} {down.length > 1 ? 'go' : 'goes'} steeply downhill, where the trainer cannot hold you back.{/if}
            {#if early}The route ends {early.inside ? 'in' : 'before'} round {early.round}.{/if}
        </span></p>
    {/if}
</div>

<style>
    .profile {
        display: flex;
        flex-direction: column;
        gap: 4px;
    }
    .plot {
        position: relative;
        height: 60px;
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
        fill: var(--tan-2);
    }
    .hard {
        stroke: var(--ink);
        stroke-width: 1.5;
    }
    .line {
        fill: none;
        stroke: var(--ink);
        stroke-width: 2;
    }
    b {
        position: absolute;
        bottom: 2px;
        transform: translateX(-50%);
        font: 700 13px/1.2 var(--mono);
    }
    .ends {
        display: flex;
        justify-content: space-between;
        align-items: baseline;
        color: var(--ink-soft);
        font-size: 13px;
        line-height: 20px;
    }
    strong {
        display: flex;
        align-items: center;
        gap: 9px;
        color: var(--ink);
        font: 700 15px/20px var(--mono);
    }
    strong i {
        width: 1px;
        height: 12px;
        background: var(--line-strong);
    }
    p {
        display: flex;
        gap: 7px;
        margin: 2px 0 0;
        font-size: 14px;
        line-height: 1.35;
    }
    p :global(svg) {
        flex: none;
        margin-top: 1px;
        color: var(--coral);
    }
</style>
