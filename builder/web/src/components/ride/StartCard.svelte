<script lang="ts">
    import Icon from '../../lib/ui/Icon.svelte';
    import Segmented from '../../lib/ui/Segmented.svelte';
    import { formatDistance, formatHeight } from '../../lib/settings/format';
    import { RANGES, settings, updateSettings } from '../../lib/settings/settings.svelte';
    import { hasBluetooth } from '../../lib/trailview/ride/sensors';
    import type { Mode, RideSession } from '../../lib/trailview/ride/session.svelte';
    import { TIMES } from '../../lib/trailview/ride/workouts';
    import RouteStart from './RouteStart.svelte';
    import Stepper from './Stepper.svelte';
    import WorkoutMenu from './WorkoutMenu.svelte';
    import { downhill, overrun, roundsText, wholeText } from './workout';

    /** The route, from where and how to ride it, and the rider. The ride has no start key: it starts when the rider pedals. */
    let { session, onConnect }: { session: RideSession; onConnect: () => void } = $props();

    const TRY_W = 180, STEPS = 12;
    const day = (at: number) => new Date(at * 1000).toLocaleDateString('en-GB', { day: 'numeric', month: 'long' });
    const modes = $derived<{ value: Mode; label: string }[]>([
        { value: 'free', label: 'Just ride' }, { value: 'workout', label: 'Workout' },
        ...session.last ? [{ value: 'again' as const, label: 'Your last ride' }] : [],
    ]);
    const text = $derived(session.mode === 'again' && session.rival ? `Your ride of ${day(session.rival.summary.start)} rides along, a white ring on the road.` : 'The road sets the effort.');
    const trains = $derived(session.mode === 'workout'), plan = $derived(session.workout), asks = $derived(trains && !settings.ftp && !plan.test);
    const length = $derived(session.route.length);
    let adjusting = $state(false), edits = $state(false);
    const rider = (key: 'ftp' | 'maxHr') => (value: number) => {
        updateSettings({ [key]: value ? { value: Math.round(value), at: Math.floor(Date.now() / 1000), device: false } : null });
        session.choose(session.mode);
    };
    const time = (by: number) => {
        const next = TIMES[TIMES.indexOf(session.choice.minutes) + by];
        return next && (() => session.train({ minutes: next }));
    };
    const whole = $derived(plan.parts.reduce((sum, part) => sum + part.seconds, 0));
    const longer = $derived(overrun(plan, session.choice.minutes));
    const warning = $derived.by(() => {
        if (!trains || asks || !session.whole) return undefined;
        // The easy end of a workout may be missing, and the steps of the ramp that hardly anybody holds.
        const { stretches, whole: { end } } = session, needed = Math.min(plan.id === 'ramp' ? STEPS : Infinity, plan.parts.filter(({ effort }) => effort !== 'rest').length);
        if (end >= length - 1 && (stretches.length < needed || stretches.length === needed && stretches.at(-1)!.to >= length - 1)) return `The route ends after about ${wholeText(session.whole.seconds)}, before the workout does.`;
        const down = downhill(stretches.slice(0, needed), at => session.route.grade(at));
        if (plan.test) return down.length ? 'The test goes steeply downhill in parts, where the trainer cannot hold you back.' : undefined;
        return down.length ? `${roundsText(down)} ${down.length > 1 ? 'go' : 'goes'} steeply downhill, where the trainer cannot hold you back.` : undefined;
    });
</script>

{#snippet field(label: string, unit: string, value: number | undefined, { min, max }: { min: number; max: number }, set: (value: number) => void)}
    <label><span>{label}</span>
        <span class="obc-field"><input type="number" inputmode="numeric" {min} {max} {value} placeholder="–" onchange={event => set(event.currentTarget.valueAsNumber)} />{unit}</span>
    </label>
{/snippet}

<section class="obc-float" class:trains aria-label="Ride indoors">
    <header>
        <h2>{session.plan.name}</h2>
        <strong>{formatDistance(length - session.from)}<i></i>{formatHeight(session.plan.climb(session.from / length))} up</strong>
        <Segmented label="What to ride" options={modes} value={session.mode} onChange={mode => session.choose(mode)} />
    </header>
    <RouteStart {session}>
        {#if trains}
            {#if plan.test}<span class="soft">It takes {plan.id === 'ramp' ? 'about 25\u00a0min' : wholeText(whole)}</span>
            {:else}<span class="soft">{longer ? `It takes ${wholeText(longer)}. ` : ''}I have</span><Stepper label="Time" text={`${session.choice.minutes}\u00a0min`} width="74px" less={time(-1)} more={time(1)} />{/if}
        {/if}
    </RouteStart>
    {#if trains}<WorkoutMenu {session} {adjusting} onThreshold={rider('ftp')} />{:else}<p>{text}</p>{/if}
    {#if warning}<p class="warning"><Icon name="warning" size={16} />{warning}</p>{/if}
    <div class="go">
        {#if edits || !trains}
            {@render field(trains ? 'Weight' : 'You, bike and bags', 'kg', session.mass, { min: 40, max: 200 }, mass => session.weigh(mass))}
            {@render field(trains ? 'Threshold' : 'Threshold power', 'W', settings.ftp?.value, RANGES.ftp, rider('ftp'))}
            {@render field('Highest heart rate', 'bpm', settings.maxHr?.value, RANGES.maxHr, rider('maxHr'))}
            {#if trains}<button type="button" class="obc-key obc-small" onclick={() => edits = false}>Done</button>{/if}
        {:else}
            <span class="me">{session.mass} kg{#if settings.ftp}<i></i>{settings.ftp.value} W threshold{/if}{#if settings.maxHr}<i></i>{settings.maxHr.value} bpm{/if}</span>
            <button type="button" class="obc-key obc-small obc-quiet" onclick={() => edits = true}>Change</button>
        {/if}
        {#if !hasBluetooth() && !session.trainer}<span class="soft">This browser cannot connect a trainer: use Chrome or Edge.</span>{/if}
        <span class="keys">
            {#if trains && !plan.test && !asks}<button type="button" class="obc-key" aria-pressed={adjusting} onclick={() => adjusting = !adjusting}>Adjust</button>{/if}
            {#if session.trainer}<strong>Start pedalling.</strong>
            {:else}
                <button type="button" class="obc-key" disabled={asks} onclick={() => session.pretendWatts(TRY_W)}>Try without</button>
                {#if hasBluetooth()}<button type="button" class="obc-key obc-amber" disabled={session.connecting.trainer} onclick={onConnect}>{session.connecting.trainer ? 'Connecting…' : 'Connect trainer'}</button>{/if}
            {/if}
        </span>
    </div>
</section>

<style>
    section {
        display: flex;
        flex-direction: column;
        gap: 10px;
        width: 680px;
        max-width: 100%;
        /* The figures under it stay in sight. */
        max-height: calc(100dvh - var(--strip-height) - 32px);
        box-sizing: border-box;
        overflow: auto;
        padding: 12px 18px 0;
    }
    section.trains {
        width: 1040px;
    }
    /* The figures take two rows. */
    @media (max-width: 1160px) {
        section {
            max-height: calc(100dvh - 271px);
        }
    }
    header {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 6px 18px;
    }
    h2 {
        margin: 0;
        overflow: hidden;
        font: 800 20px/1.3 var(--sans);
        text-overflow: ellipsis;
        white-space: nowrap;
    }
    header strong {
        display: flex;
        flex: none;
        align-items: center;
        gap: 9px;
        margin-right: auto;
        font: 700 15px/20px var(--mono);
    }
    i {
        display: inline-block;
        width: 1px;
        height: 12px;
        background: var(--line-strong);
    }
    p {
        margin: 0;
        color: var(--ink-soft);
        font-size: 15px;
        line-height: 1.4;
    }
    .soft {
        color: var(--ink-soft);
    }
    .warning {
        display: flex;
        align-items: center;
        gap: 7px;
        color: var(--ink);
    }
    .warning :global(svg) {
        flex: none;
        color: var(--coral);
    }
    /* On a low screen the card scrolls under the keys. */
    .go {
        position: sticky;
        z-index: 1;
        bottom: 0;
        flex: none;
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 8px 14px;
        min-height: 40px;
        padding: 10px 0;
        border-top: 1px solid var(--line);
        background: inherit;
        font-size: 15px;
    }
    .me {
        display: flex;
        align-items: center;
        gap: 9px;
    }
    .me + button {
        margin-left: -8px;
        color: var(--ink-soft);
        text-decoration: underline;
        text-underline-offset: 3px;
    }
    label {
        display: flex;
        align-items: center;
        gap: 7px;
        color: var(--ink-soft);
        font-size: 14px;
    }
    section:not(.trains) label {
        flex-direction: column;
        align-items: flex-start;
        gap: 4px;
    }
    label .obc-field {
        gap: 4px;
        width: 88px;
        height: 34px;
        padding: 0 10px;
        color: var(--ink-soft);
        font-size: 13px;
    }
    section:not(.trains) .obc-field {
        width: 120px;
    }
    input {
        color: var(--ink);
        font: 700 15px/1 var(--mono);
        appearance: textfield;
    }
    input::-webkit-inner-spin-button {
        appearance: none;
    }
    .keys {
        display: flex;
        align-items: center;
        gap: 8px;
        margin-left: auto;
    }
    .keys strong {
        font-size: 17px;
    }
</style>
