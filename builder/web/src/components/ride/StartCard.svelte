<script lang="ts">
    import Segmented from '../../lib/ui/Segmented.svelte';
    import { formatDistance, formatHeight } from '../../lib/settings/format';
    import { RANGES, settings, updateSettings } from '../../lib/settings/settings.svelte';
    import { hasBluetooth } from '../../lib/trailview/ride/sensors';
    import type { Mode, RideSession } from '../../lib/trailview/ride/session.svelte';
    import RouteStart from './RouteStart.svelte';
    import SessionProfile from './SessionProfile.svelte';
    import WorkoutCard from './WorkoutCard.svelte';

    /** The route, from where and how to ride it, and the rider. The ride has no start key: it starts when the rider pedals. */
    let { session, connecting, onConnect }: { session: RideSession; connecting: boolean; onConnect: () => void } = $props();

    const TRY_W = 180;
    const day = (at: number) => new Date(at * 1000).toLocaleDateString('en-GB', { day: 'numeric', month: 'long' });
    const modes = $derived<{ value: Mode; label: string }[]>([
        { value: 'free', label: 'Just ride' }, { value: 'intervals', label: 'Intervals' },
        ...session.last ? [{ value: 'again' as const, label: 'Your last ride' }] : [],
    ]);
    const text = $derived(session.mode === 'again' && session.rival ? `Your ride of ${day(session.rival.summary.start)} rides along, a white ring on the road.` : 'The road sets the effort.');
    const trains = $derived(session.mode === 'intervals'), asks = $derived(trains && !settings.ftp);
    const length = $derived(session.route.length);
    const now = () => Math.floor(Date.now() / 1000);
    const rider = (key: 'ftp' | 'maxHr') => (value: number) => {
        updateSettings({ [key]: value ? { value: Math.round(value), at: now(), device: false } : null });
        session.choose(session.mode);
    };
</script>

{#snippet field(label: string, unit: string, value: number | undefined, { min, max }: { min: number; max: number }, set: (value: number) => void)}
    <label><span>{label}</span>
        <span class="obc-field"><input type="number" inputmode="numeric" {min} {max} {value} placeholder="–" onchange={event => set(event.currentTarget.valueAsNumber)} />{unit}</span>
    </label>
{/snippet}

<section class="obc-float" aria-label="Ride indoors">
    <header>
        <h2>{session.plan.name}</h2>
        <strong>{formatDistance(length - session.from)}<i></i>{formatHeight(session.plan.climb(session.from / length))} up</strong>
    </header>
    <RouteStart {session} />
    <Segmented label="What to ride" options={modes} value={session.mode} onChange={mode => session.choose(mode)} />
    {#if asks}
        <!-- The one thing that intervals cannot do without stands where the workout will. -->
        <label class="ask">
            <span class="obc-field"><input type="number" inputmode="numeric" min={RANGES.ftp.min} max={RANGES.ftp.max} placeholder="–" aria-label="Threshold power in watts" onchange={event => rider('ftp')(event.currentTarget.valueAsNumber)} />W</span>
            <span><strong>Your threshold power</strong> is the most that you can hold for an hour. The hard stretches are set from it.</span>
        </label>
    {:else if trains}<WorkoutCard {session} />
    {:else}<p>{text}</p>{/if}
    {#if trains && !asks}<SessionProfile {session} />{/if}
    <div class="you" class:two={asks}>
        {@render field('You, bike and bags', 'kg', session.mass, { min: 40, max: 200 }, mass => session.weigh(mass))}
        {#if !asks}{@render field('Threshold power', 'W', settings.ftp?.value, RANGES.ftp, rider('ftp'))}{/if}
        {@render field('Highest heart rate', 'bpm', settings.maxHr?.value, RANGES.maxHr, rider('maxHr'))}
    </div>
    <div class="go">
        {#if session.trainer}<strong>Start pedalling.</strong>
        {:else}
            <span>{hasBluetooth() ? 'The ride starts when you pedal.' : 'This browser cannot connect a trainer: use Chrome or Edge.'}</span>
            <button type="button" class="obc-key" class:obc-quiet={hasBluetooth()} onclick={() => session.pretendWatts(TRY_W)}>Try without</button>
            {#if hasBluetooth()}<button type="button" class="obc-key obc-amber" disabled={connecting} onclick={onConnect}>{connecting ? 'Connecting…' : 'Connect trainer'}</button>{/if}
        {/if}
    </div>
</section>

<style>
    section {
        display: flex;
        flex-direction: column;
        gap: 12px;
        width: var(--ride-plate);
        max-width: 100%;
        box-sizing: border-box;
        padding: 14px 16px 12px;
    }
    /* A low window: the fullest card ends above the figures. */
    @media (max-height: 800px) {
        section {
            gap: 10px;
            padding-block: 12px 10px;
        }
    }
    header {
        display: flex;
        align-items: baseline;
        justify-content: space-between;
        gap: 16px;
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
        font: 700 15px/20px var(--mono);
    }
    header i {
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
    .ask {
        display: flex;
        align-items: center;
        gap: 14px;
        font-size: 15px;
        line-height: 1.4;
    }
    .ask .obc-field {
        flex: none;
        width: 112px;
        height: 48px;
        border: 1.5px solid var(--ink);
        font-size: 15px;
    }
    .ask input {
        font-size: 22px;
    }
    .you {
        display: grid;
        grid-template-columns: repeat(3, 1fr);
        gap: 12px;
    }
    .you.two {
        grid-template-columns: repeat(2, 1fr);
    }
    .you label > span:first-child {
        display: block;
        margin-bottom: 4px;
        color: var(--ink-soft);
        font-size: 13px;
    }
    .you .obc-field {
        gap: 4px;
        height: 34px;
        padding: 0 10px;
        color: var(--ink-soft);
        font-size: 13px;
    }
    input {
        color: var(--ink);
        font: 700 15px/1 var(--mono);
        appearance: textfield;
    }
    input::-webkit-inner-spin-button {
        appearance: none;
    }
    .go {
        display: flex;
        align-items: center;
        gap: 8px;
        min-height: 40px;
        padding-top: 12px;
        border-top: 1px solid var(--line);
        font-size: 15px;
    }
    .go span {
        margin-right: auto;
        color: var(--ink-soft);
    }
    .go strong {
        font-size: 17px;
    }
</style>
