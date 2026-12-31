<script lang="ts">
    import Segmented from '../../lib/ui/Segmented.svelte';
    import { LIMITS, stepped, WORKOUTS, type Workout } from '../../lib/trailview/ride/intervals';
    import type { RideSession } from '../../lib/trailview/ride/session.svelte';
    import Stepper from './Stepper.svelte';
    import { sameWorkout, spanText } from './workout';

    /** The workout as a coach would say it: each number has its keys, and the common sessions are one press away. */
    let { session }: { session: RideSession } = $props();

    /** A press changes the share by this many percent: the common sessions are all on such a step. */
    const SHARE_STEP = 2;
    const workout = $derived(session.workout);
    const name = ({ rounds, hard }: Workout) => `${rounds} × ${spanText(hard)}`;
    const common = WORKOUTS.map((workout, i) => ({ value: String(i), label: name(workout) }));
    const set = (change: Partial<Workout>) => session.train({ ...workout, ...change });
    const count = (key: 'rounds' | 'share', by: number) => {
        const next = Math.max(LIMITS[key][0], Math.min(LIMITS[key][1], workout[key] + by));
        return next === workout[key] ? undefined : () => set({ [key]: next });
    };
    const span = (key: 'warm' | 'hard' | 'rest', by: 1 | -1) => {
        const next = stepped(workout[key], by, key === 'hard' ? undefined : 0);
        return next.much === workout[key].much ? undefined : () => set({ [key]: next });
    };
    const timed = $derived(workout.hard.in === 's');
</script>

<Segmented compact label="Common sessions" options={common} value={String(WORKOUTS.findIndex(one => sameWorkout(one, workout)))} onChange={i => session.train(WORKOUTS[+i])} />
<p>
    <span>
        <Stepper label="Rounds" text={String(workout.rounds)} width="34px" less={count('rounds', -1)} more={count('rounds', 1)} />
        ×
        <Stepper label="A hard stretch" text={spanText(workout.hard)} width="74px" less={span('hard', -1)} more={span('hard', 1)} />
        <button type="button" class="obc-key obc-small obc-quiet" title={timed ? 'Set a hard stretch by its distance' : 'Set a hard stretch by its time'}
            onclick={() => set({ hard: timed ? { in: 'm', much: 1000 } : { in: 's', much: 240 } })}>{timed ? 'or km' : 'or min'}</button>
        at
        <Stepper label="Percent of your threshold power" text={`${workout.share}\u00a0%`} width="62px" less={count('share', -SHARE_STEP)} more={count('share', SHARE_STEP)} />
        <strong><i style:background={`var(--zone-${session.zone + 1})`}></i>{session.target}<small>&nbsp;W</small></strong>
    </span>
    <span>
        after
        <Stepper label="Warm-up" text={spanText(workout.warm)} width="74px" less={span('warm', -1)} more={span('warm', 1)} />
        of warm-up, with
        <Stepper label="Rest" text={spanText(workout.rest)} width="74px" less={span('rest', -1)} more={span('rest', 1)} />
        easy between.
    </span>
</p>

<style>
    p {
        display: flex;
        flex-direction: column;
        gap: 8px;
        margin: 0;
        font-size: 15px;
    }
    p > span {
        display: flex;
        align-items: center;
        gap: 8px;
        white-space: nowrap;
    }
    .obc-quiet {
        margin: 0 -4px;
        color: var(--ink-soft);
        text-decoration: underline;
        text-underline-offset: 3px;
    }
    strong {
        display: flex;
        align-items: center;
        margin-left: 2px;
        font: 700 17px/1 var(--mono);
        font-variant-numeric: tabular-nums;
    }
    strong small {
        font-size: 13px;
        font-weight: 400;
    }
    i {
        width: 12px;
        height: 12px;
        margin-right: 7px;
        border: 1.5px solid var(--ink);
        border-radius: 2px;
    }
</style>
