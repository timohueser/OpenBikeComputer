<script lang="ts">
    import type { Round, Workout } from '../../lib/trailview/ride/intervals';
    import { against, clockText, ON, roundResult } from './workout';
    import { formatDistance } from '../../lib/settings/format';

    /** The watts of each hard stretch as a bar against the line of the target. A stretch that the rider left early is
     * an empty bar with what was ridden of it. */
    let { rounds, workout, target, zone }: { rounds: readonly Round[]; workout: Workout; target: number; zone: number } = $props();

    /** The plot goes from this share of the target to this one, so that the 5 % of "on it" can be seen. */
    const LOW = 0.6, HIGH = 1.25;
    const at = (share: number) => Math.max(0, Math.min(1, (share - LOW) / (HIGH - LOW))) * 100;
    const bars = $derived(rounds.map(round => {
        const { watts, cut } = roundResult(round, workout.hard);
        return { watts: Math.round(watts), cut, height: Math.max(4, at(watts / target)), stands: against(watts, target), rode: workout.hard.in === 's' ? clockText(round.seconds) : formatDistance(round.metres) };
    }));
    const said = $derived(bars.map(({ watts, cut, rode }, i) => `round ${i + 1}: ${watts} W${cut ? `, ended after ${rode}` : ''}`).join('; '));
</script>

<div class="rounds" role="img" aria-label={`Hard stretches against the target of ${target} W, ${said}`} style:--zone={`var(--zone-${zone + 1})`} style:--count={workout.rounds} style:--aim={1 - at(1) / 100}>
    <div class="plot">
        <i class="within" style:bottom={`${at(1 - ON)}%`} style:top={`${100 - at(1 + ON)}%`}></i>
        <i class="target" style:bottom={`${at(1)}%`}></i>
        {#each bars as { height, cut }, i (i)}<span class="bar" class:cut style:height={`${height}%`} style:grid-column={i + 1}></span>{/each}
    </div>
    <span class="aim"><b>{target}<small>&nbsp;W</small></b>target</span>
    <div class="under">
        {#each bars as { watts, cut, rode }, i (i)}<span><b>{watts}</b>{#if cut}<small>{rode}</small>{/if}</span>{/each}
        {#each { length: Math.max(0, workout.rounds - bars.length) } as _, i (i)}<span><b class="none">–</b></span>{/each}
    </div>
</div>

<style>
    .rounds {
        display: grid;
        grid-template-columns: 1fr auto;
        gap: 4px 12px;
    }
    .plot, .under {
        display: grid;
        grid-template-columns: repeat(var(--count), minmax(0, 1fr));
        column-gap: clamp(2px, calc(120px / var(--count)), 14px);
    }
    .plot {
        position: relative;
        align-items: end;
        height: 76px;
        border-bottom: 1.5px solid var(--ink);
    }
    i {
        position: absolute;
        inset-inline: 0;
    }
    .within {
        background: var(--tan-1);
    }
    .target {
        z-index: 1;
        border-top: 1.5px solid var(--ink);
    }
    .bar {
        position: relative;
        grid-row: 1;
        box-sizing: border-box;
        max-width: 72px;
        width: 100%;
        justify-self: center;
        border: 1.5px solid var(--ink);
        border-bottom: 0;
        border-radius: 2px 2px 0 0;
        background: var(--zone);
    }
    .bar.cut {
        border-style: dashed;
        background: var(--panel);
    }
    .aim {
        display: flex;
        flex-direction: column;
        align-self: start;
        /* Its number stands at the line of the target. */
        margin-top: calc(76px * var(--aim) - 10px);
        color: var(--ink-soft);
        font-size: 13px;
        line-height: 16px;
    }
    .aim b, .under b {
        color: var(--ink);
        font: 700 15px/20px var(--mono);
        font-variant-numeric: tabular-nums;
    }
    small {
        font-size: 12px;
        font-weight: 400;
    }
    .under span {
        display: flex;
        flex-direction: column;
        align-items: center;
        min-width: 0;
    }
    .under small {
        color: var(--ink-soft);
        font: 400 12px/16px var(--mono);
    }
    .under .none {
        color: var(--key-off);
    }
</style>
