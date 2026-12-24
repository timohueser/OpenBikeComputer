<script lang="ts">
    import { formatDistance, unitApart } from '../../lib/settings/format';
    import { appearance } from '../../lib/theme.svelte';
    import type { Span } from '../../lib/trailview/ride/intervals';
    import type { RideSession, Training } from '../../lib/trailview/ride/session.svelte';
    import { against, clockText, ON, onZone } from './workout';

    /** What the workout asks now, to read from the saddle: the watts and what is left of the part, and under them a
     * band that shows the rider against the target in a hard stretch and the rest that runs out in an easy part.
     * Each place has a fixed box, so that nothing moves when a digit or the part changes. */
    let { session, training }: { session: RideSession; training: Training } = $props();

    /** The band shows the watts from this far under the target to this far over it. */
    const REACH = 0.3;
    const hard = $derived(training.hard), target = $derived(session.target ?? 0), rounds = $derived(session.workout.rounds);
    const left = $derived.by((): [string, string] => {
        const { in: unit, much }: Span = training.left;
        return unit === 's' ? [clockText(Math.ceil(much)), ''] : unitApart(formatDistance(much));
    });
    const stands = $derived(against(session.now.watts, target));
    const needle = $derived(Math.max(0, Math.min(1, (session.now.watts / (target || 1) - 1 + REACH) / (2 * REACH))) * 100);
    /** The share of the easy part that is left. */
    const rest = $derived.by(() => {
        const whole = training.number === 1 ? session.workout.warm : session.workout.rest;
        return whole.in === training.left.in && whole.much > 0 ? Math.min(1, training.left.much / whole.much) * 100 : 0;
    });
    const skips = $derived(hard ? 'End this round' : training.number === 1 ? 'Skip the warm-up' : 'Skip the rest');
</script>

<div class="task obc-float" class:hard={hard && !training.over} style:--zone={`var(--zone-${session.zone + 1})`} style:--on-zone={onZone(session.zone, appearance.dark)}
    role="group" aria-label="The workout">
    {#if training.over}
        <strong>Done</strong><span class="rest">All {rounds} rounds. Ride on as long as you like.</span>
    {:else}
        <strong>{#if hard}{target}<small>&nbsp;W</small>{:else}Easy{/if}</strong>
        <strong class="left">{left[0]}<small>{left[1]}</small></strong>
        <span class="more"><small>{hard ? 'Round' : `Then round ${training.number} of ${rounds}`}</small>
            {#if hard}<b>{training.number} of {rounds}</b>{:else}<b>{target}&nbsp;W</b>{/if}</span>
        <button type="button" class="obc-key obc-square" aria-label={skips} title={skips} onclick={() => session.skip()}>
            <svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true"><path d="M6 5.5 14.5 12 6 18.5ZM18 5v14" /></svg>
        </button>
    {/if}
    <div class="band" class:on={hard && stands === 'on'} class:full={training.over} aria-hidden="true">
        {#if training.over}<i class="fill"></i>
        {:else if hard}<i class="window" style:left={`${50 - ON / REACH * 50}%`} style:right={`${50 - ON / REACH * 50}%`}></i><i class="needle" style:left={`${needle}%`}></i>
        {:else}<i class="fill" style:width={`${rest}%`}></i>{/if}
    </div>
    {#if hard && !training.over}<span class="said" role="status">{stands === 'on' ? 'On target' : stands === 'under' ? 'Under the target' : 'Over the target'}</span>{/if}
</div>

<style>
    .task {
        box-sizing: border-box;
        display: grid;
        grid-template-columns: 158px 150px 1fr 38px;
        grid-template-rows: 50px 24px;
        align-items: center;
        gap: 9px 14px;
        width: var(--ride-plate);
        max-width: 100%;
        padding: 10px 16px 14px 18px;
        white-space: nowrap;
        transition: background-color var(--open) var(--arrive);
    }
    .task.hard {
        background: var(--zone);
        color: var(--on-zone);
    }
    strong {
        overflow: hidden;
        font: 700 46px/50px var(--mono);
        font-variant-numeric: tabular-nums;
        letter-spacing: -0.02em;
    }
    strong small {
        font-size: 20px;
        font-weight: 400;
        letter-spacing: 0;
    }
    .more {
        display: flex;
        flex-direction: column;
        justify-content: center;
        gap: 1px;
        min-width: 0;
    }
    .more small {
        font-size: 15px;
        line-height: 18px;
    }
    .more b {
        font: 700 24px/28px var(--mono);
        font-variant-numeric: tabular-nums;
    }
    .rest {
        grid-column: 2 / -1;
        font-size: 18px;
    }
    svg {
        fill: none;
        stroke: currentColor;
        stroke-width: 2;
        stroke-linecap: round;
        stroke-linejoin: round;
    }
    .band {
        position: relative;
        grid-column: 1 / -1;
        box-sizing: border-box;
        height: 24px;
        border: 1.5px solid var(--ink);
        border-radius: 3px;
        background: var(--panel);
        overflow: hidden;
    }
    .task.hard .band {
        border-color: var(--on-amber);
    }
    i {
        position: absolute;
        top: 0;
        bottom: 0;
    }
    .fill {
        left: 0;
        border-right: 1.5px solid var(--ink);
        background: var(--zone-1);
    }
    .full .fill {
        right: 0;
        border: 0;
        background: var(--zone);
    }
    .window {
        border-inline: 1.5px solid var(--ink);
        background: var(--tan-2);
        transition: background-color var(--tint) linear;
    }
    .needle {
        width: 12px;
        margin-left: -6px;
        border-radius: 1px;
        background: var(--ink);
        transition: left 400ms linear, background-color var(--tint) linear;
    }
    /* On the target the window turns to ink and the needle shows light in it: a change of form, not only of place. */
    .on .window {
        background: var(--ink);
    }
    .on .needle {
        background: var(--panel);
    }
    .said {
        position: absolute;
        width: 1px;
        height: 1px;
        overflow: hidden;
        clip-path: inset(50%);
    }
    /* A narrow window: the plate ends before the key of the day at the left. */
    @media (max-width: 1080px) {
        .task {
            width: 540px;
        }
    }
    @media (prefers-reduced-motion: reduce) {
        .needle {
            transition: none;
        }
    }
</style>
