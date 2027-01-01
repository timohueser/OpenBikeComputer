<script lang="ts">
    import type { Round } from '../../lib/trailview/ride/intervals';
    import type { Plan } from '../../lib/trailview/ride/workouts';
    import { clockText, isCut, zoneColour } from './workout';

    /** The watts of each round as a bar in the colour of its effort, against the line of what it asked for. A round that the
     * rider left early is an empty bar with the time that was ridden of it. */
    let { rounds, plan }: { rounds: readonly Round[]; plan: Plan } = $props();

    /** More bars than this have no number. */
    const NAMED = 12, HIGH_PX = 84;
    const bars = $derived(rounds.map(round => ({ ...round, watts: Math.round(round.joules / round.seconds), cut: isCut(round) })));
    const most = $derived(Math.max(...bars.flatMap(({ watts, target }) => [watts, target])) * 1.04);
    const said = $derived(bars.map(({ number, watts, target, cut, seconds }) => `round ${number}: ${watts} W of ${Math.round(target)} W${cut ? `, ended after ${clockText(seconds)}` : ''}`).join('; '));
</script>

<div class="rounds" role="img" aria-label={`The rounds against their targets, ${said}`} style:--count={plan.id === 'ramp' ? bars.length : plan.rounds}>
    {#each bars as { number, watts, target, effort, cut, seconds }, i (number)}
        <div class="round">
            <span class="plot" style:height={`${HIGH_PX}px`}>
                <i class="bar" class:cut style:height={`${Math.max(4, watts / most * 100)}%`} style:background={cut ? undefined : zoneColour(effort)} style:animation-delay={`${Math.round(120 + 380 * (1 - (1 - i / bars.length) ** 1.6))}ms`}></i>
                <i class="target" style:bottom={`${target / most * 100}%`}></i>
            </span>
            {#if bars.length <= NAMED}<b>{watts}</b>{#if cut}<small>{clockText(seconds)}</small>{/if}{/if}
        </div>
    {/each}
</div>

<style>
    .rounds {
        display: grid;
        grid-template-columns: repeat(var(--count), minmax(0, 1fr));
        column-gap: clamp(2px, calc(120px / var(--count)), 14px);
    }
    .round {
        display: flex;
        flex-direction: column;
        align-items: center;
        min-width: 0;
    }
    .plot {
        position: relative;
        display: flex;
        align-items: flex-end;
        justify-content: center;
        width: 100%;
        border-bottom: 1.5px solid var(--ink);
    }
    .bar {
        box-sizing: border-box;
        width: 100%;
        max-width: 72px;
        border: 1.5px solid var(--ink);
        border-bottom: 0;
        border-radius: 2px 2px 0 0;
        transform-origin: 0 100%;
        animation: grow 520ms var(--arrive) backwards;
    }
    .bar.cut {
        border-style: dashed;
        background: var(--panel);
    }
    .target {
        position: absolute;
        left: 50%;
        width: calc(100% + 6px);
        max-width: 88px;
        border-top: 2px solid var(--ink);
        transform: translateX(-50%);
    }
    b {
        font: 700 15px/22px var(--mono);
        font-variant-numeric: tabular-nums;
    }
    small {
        color: var(--ink-soft);
        font: 400 12px/16px var(--mono);
    }
    @keyframes grow {
        from { transform: scaleY(0); }
    }
    @media (prefers-reduced-motion: reduce) {
        .bar { animation: none; }
    }
</style>
