<script lang="ts">
    import Figures from '../../lib/ui/Figures.svelte';
    import Icon from '../../lib/ui/Icon.svelte';
    import { drop } from '../../lib/ui/motion';
    import { surfaceBarColors } from '../../lib/planner/surface-data';
    import { formatCount, formatDistance, formatHeight, formatPercent, formatSpeed, unitApart } from '../../lib/settings/format';
    import { RANGES, settings, updateSettings } from '../../lib/settings/settings.svelte';
    import { heartRateZones, powerZones, zoneOf, type Zone } from '../../lib/settings/zones';
    import { GEARS } from '../../lib/trailview/ride/ride';
    import { hasBluetooth, type Link } from '../../lib/trailview/ride/sensors';
    import type { RideSession } from '../../lib/trailview/ride/session.svelte';
    import Gauge from './Gauge.svelte';
    import RoadAhead from './RoadAhead.svelte';
    import Rounds from './Rounds.svelte';
    import StartCard from './StartCard.svelte';
    import TaskPlate from './TaskPlate.svelte';
    import { clockText as time, result } from './workout';

    /** The ride over the view: what the ride asks on a plate at the top, and the figures and the road ahead at the bottom,
     * large enough to read from the saddle. The view between them stays free. */
    let { session, onLeave }: { session: RideSession; /** After the ride: with `see`, to its page. */ onLeave: (see?: boolean) => void } = $props();

    const PRETEND_W = 10;
    const now = $derived(session.now), ahead = $derived(session.ahead);
    const power = $derived(settings.ftp ? powerZones(settings.ftp.value) : undefined);
    const heart = $derived(settings.maxHr ? heartRateZones(settings.maxHr.value) : undefined);
    const training = $derived(session.mode === 'workout' ? session.training : undefined), part = $derived(training?.plan.parts[training.part]);
    /** The gauge of the power marks the zone of a hard part. */
    const aim = $derived(power && part && part.effort !== 'rest' ? zoneOf(power, part.watts) : undefined);
    /** The rider has answered the offer of a threshold power. `was` is the one before the answer, which the words go on to tell. */
    let settled = $state.raw<{ was?: number }>();
    const told = $derived(training && result(training, settled ? settled.was : settings.ftp?.value));
    /** The settings would change a power outside their range. */
    const offer = $derived(told?.used && told.used >= RANGES.ftp.min && told.used <= RANGES.ftp.max ? told.used : undefined);
    const shifts = $derived(!!session.trainer?.controls);
    let failure = $state('');

    /** The workout that has just been ridden keeps the threshold power that it was made with. */
    function take(watts: number) {
        settle();
        updateSettings({ ftp: { value: watts, at: Math.floor(Date.now() / 1000), device: false } });
    }

    function settle() {
        settled = { was: settings.ftp?.value };
    }

    async function connect(sensor: 'trainer' | 'heart') {
        failure = '';
        try {
            await session.connect(sensor);
        } catch (error) {
            console.error('Ride:', error);
            failure = sensor === 'trainer' ? 'The trainer did not answer. Close other apps that use it, and try again.'
                : 'The heart rate sensor did not answer. Turn its broadcast on, and try again.';
        }
    }

    const SHIFTS: Record<string, number> = { ArrowRight: 1, ArrowLeft: -1, PageUp: 1, PageDown: -1, '+': 1, '=': 1, '-': -1 };
    /** Before the engine, which walks with the arrows and the letters. A clicker for presentations sends the page keys. The card
     * of the day and the weather has keys of its own. */
    function keys(event: KeyboardEvent) {
        if (event.ctrlKey || event.metaKey || event.altKey || (event.target as HTMLElement).closest?.('input, [role="radiogroup"], #trailview-conditions')) return;
        const by = SHIFTS[event.key], watts = event.key === 'ArrowUp' ? PRETEND_W : event.key === 'ArrowDown' ? -PRETEND_W : 0;
        if (by && shifts && session.on) session.shift(by);
        if (watts && session.pretend !== null) session.pretendWatts(session.pretend + watts);
        if (by || watts) event.preventDefault();
        if (by || watts || /^([wasdqef]|shift)$/i.test(event.key)) event.stopPropagation();
    }
</script>

<svelte:window onkeydowncapture={keys} />

<!-- The digits have a box as wide as the most that the figure takes, and the unit stands at its end: nothing moves when a digit comes. -->
{#snippet figure(value: string | number | undefined, unit: string, digits = 3)}<span class="value" class:off={value === undefined}><span style:min-width={`${digits}ch`}>{value ?? '–'}</span><small>{unit}</small></span>{/snippet}

{#snippet amount(text: string)}{@const [value, unit] = unitApart(text)}<b>{value}<small>{unit}</small></b>{/snippet}

{#snippet sensor(which: 'trainer' | 'heart', label: string, unit: string, value: number | undefined, mean: number | undefined, link: Link | undefined, zones: Zone[] | undefined, aim?: number)}
    <div class="cell">
        <span class="name">{label}
            {#if which === 'trainer' && session.pretend !== null}<span class="caps" aria-hidden="true" title="Arrow up and down change the power"><kbd class="obc-kbd">↓</kbd><kbd class="obc-kbd">↑</kbd></span>
            {:else if zones}<em class:hid={!value}><span>Zone&nbsp;</span>{zoneOf(zones, value ?? 0) + 1}</em>{/if}</span>
        {#if which === 'heart' && !link && hasBluetooth()}
            <button type="button" class="obc-key" disabled={session.connecting[which]} onclick={() => connect(which)}>{session.connecting[which] ? 'Connecting…' : 'Connect'}</button>
        {:else}{@render figure(link || which === 'trainer' && session.pretend !== null ? value : undefined, unit)}{/if}
        <span class="foot">
            {#if link === 'reconnecting'}Connecting again…
            {:else if link === 'lost'}<button type="button" class="again" disabled={session.connecting[which]} onclick={() => connect(which)}>{session.connecting[which] ? 'Connecting…' : 'Connect again'}</button>
            {:else if link || which === 'trainer' && session.pretend !== null}
                {#if zones}<Gauge {zones} value={value ?? 0} target={aim} />{:else if mean}avg {Math.round(mean)}{/if}
            {/if}
        </span>
    </div>
{/snippet}

<div class="plate">
    {#if session.state === 'ready'}
        <div in:drop><StartCard {session} onConnect={() => connect('trainer')} /></div>
    {:else if session.state === 'ended'}
        <section class="end obc-float" aria-label="The ride" in:drop>
            {#if training?.rounds.length && told}
                <h2>{told.title}</h2>
                <Rounds rounds={training.rounds} plan={training.plan} />
                <p class="told">{told.text}</p>
                {#if offer}<div class="keys">
                    {#if settled}<span>{settings.ftp?.value === offer ? `Your threshold is ${offer}\u00a0W now.` : 'Your threshold stays.'}</span>
                    {:else}
                        <button type="button" class="obc-key" onclick={settle}>{settings.ftp ? `Keep ${settings.ftp.value}\u00a0W` : 'Not now'}</button>
                        <button type="button" class="obc-key obc-amber" onclick={() => take(offer)}>Use {offer}&nbsp;W</button>
                    {/if}
                </div>{/if}
            {/if}
            <svelte:element this={training?.rounds.length ? 'p' : 'h2'} class="stored">{session.kept === undefined ? 'Storing your ride…' : session.kept === 'short' ? 'Too short to keep' : session.kept === 'failed' ? 'This ride could not be stored' : 'Your ride is stored'}</svelte:element>
            <Figures figures={[
                { label: 'Distance', text: formatDistance(now.distance) }, { label: 'Time', text: time(now.seconds) }, { label: 'Climb', text: formatHeight(now.climbed), climb: true },
                { label: 'Power', text: `${Math.round(now.mean.watts)}\u00a0W` }, { label: 'Energy', text: `${formatCount(Math.round(now.mean.watts * now.seconds / 1000))}\u00a0kJ` }, ...now.mean.bpm ? [{ label: 'Heart rate', text: `${Math.round(now.mean.bpm)}\u00a0bpm` }] : [],
            ]} />
            <div class="keys">
                {#if now.metres < session.route.length - 1}<button type="button" class="obc-key" disabled={session.kept === undefined} onclick={() => { settled = undefined; session.goOn(); }}>Ride on</button>{/if}
                {#if session.kept === undefined || typeof session.kept === 'object'}<button type="button" class="obc-key" disabled={!session.kept} onclick={() => onLeave(true)}>See the ride</button>{/if}
                <button type="button" class="obc-key obc-amber" disabled={session.kept === undefined} onclick={() => onLeave()}>Done</button>
            </div>
        </section>
    {:else if training}
        <TaskPlate {session} {training} />
    {:else if session.mode === 'again' && now.lead !== undefined}
        <div class="task obc-float">
            <strong>{formatDistance(Math.abs(now.lead))}</strong><span>{now.lead > 0 ? 'behind your last ride' : 'ahead of your last ride'}</span>
        </div>
    {/if}
</div>

{#if failure}<p class="failure obc-line obc-warn" role="alert"><Icon name="warning" /><span>{failure}</span><button type="button" onclick={() => failure = ''}>Close</button></p>{/if}

<section class="cockpit obc-float" aria-label="Figures of the ride">
    {@render sensor('trainer', session.pretend === null ? 'Power' : 'Pretend power', 'W', now.watts, now.mean.watts, session.trainerLink, power, aim)}
    {@render sensor('heart', 'Heart rate', 'bpm', now.bpm, now.mean.bpm, session.heartLink, heart)}
    <div class="cell">
        <span class="name">Cadence</span>
        {@render figure(now.cadence, 'rpm')}
        <span class="foot">{#if now.mean.cadence}avg {Math.round(now.mean.cadence)}{/if}</span>
    </div>
    <div class="cell gear" title={shifts ? undefined : 'The gears need a trainer that takes the grade.'}>
        <span class="name">Gear<button type="button" class="auto obc-key" aria-pressed={session.auto} disabled={!shifts} onclick={() => session.auto = !session.auto} title="Shifts by itself to keep your cadence">Auto</button></span>
        <span class="shift">
            <button type="button" class="obc-key obc-square" aria-label="Easier gear" title="Easier (←)" disabled={!shifts || session.state === 'ended' || session.gear === 1} onclick={() => session.shift(-1)}><Icon name="minus" /></button>
            <output class="value" class:off={!shifts}>{session.gear}</output>
            <button type="button" class="obc-key obc-square" aria-label="Harder gear" title="Harder (→)" disabled={!shifts || session.state === 'ended' || session.gear === GEARS} onclick={() => session.shift(1)}><Icon name="plus" /></button>
        </span>
        <span class="foot caps" class:hid={!shifts} aria-hidden="true"><kbd class="obc-kbd">←</kbd><kbd class="obc-kbd">→</kbd></span>
    </div>
    <div class="cell">
        {#key settings.units}{@const [speed, unit] = unitApart(formatSpeed(now.speed))}
            <span class="name">Speed</span>{@render figure(speed, unit, 4)}
        {/key}
        <span class="foot">{#if now.seconds > 1}avg {unitApart(formatSpeed(now.distance / now.seconds))[0]}{/if}</span>
    </div>
    <div class="cell way">
        <p><strong>{@render amount(formatPercent(now.grade, 1))}</strong>
            <span class="next">{ahead.kind === 'top' ? 'Top in' : ahead.kind === 'climb' ? 'Climb in' : 'End in'} {@render amount(formatDistance(ahead.metres))}{#if ahead.up >= 1}, {@render amount(formatHeight(ahead.up))} up{/if}</span></p>
        <RoadAhead route={session.route} metres={now.metres} stretches={session.stretches} />
        <p class="total">{@render amount(formatDistance(now.distance))}<b>{time(now.seconds)}</b><span>{@render amount(formatHeight(now.climbed))} up</span>
            {#if now.surface !== 'Unknown'}<span class="next"><i class="swatch" style:background={surfaceBarColors[now.surface]}></i>{now.surface}</span>{/if}</p>
    </div>
</section>

<style>
    .plate {
        /* Over the compass of the view, which a tall card reaches. */
        z-index: 2;
        position: absolute;
        top: max(12px, env(safe-area-inset-top));
        left: 50%;
        max-width: calc(100% - 24px);
        transform: translateX(-50%);
    }
    /* Where the plate of the ride would lie on the keys of the corners, it stands under them. */
    @media (max-width: 1000px) {
        .plate:has(:global(.task)) {
            top: calc(max(12px, env(safe-area-inset-top)) + 50px);
        }
    }
    .task {
        display: flex;
        align-items: baseline;
        gap: 16px;
        padding: 8px 18px 9px;
        font-size: 20px;
        white-space: nowrap;
    }
    .task span {
        font-variant-numeric: tabular-nums;
    }
    .task strong {
        font: 700 30px/1.2 var(--mono);
        font-variant-numeric: tabular-nums;
    }
    .end {
        box-sizing: border-box;
        width: 600px;
        max-width: 100%;
        display: flex;
        flex-direction: column;
        gap: 14px;
        padding: 16px 18px;
    }
    /* The road, then the effort: in one row the figures of a long ride have no room. A phone has rows of two. */
    @media (min-width: 761px) {
        .end :global(.obc-figs) {
            display: grid;
            grid-template-columns: repeat(3, minmax(0, 1fr));
            row-gap: 12px;
        }
        .end :global(.obc-fig:nth-child(3n + 1)) {
            padding-left: 0;
            border-left: 0;
        }
    }
    h2 {
        margin: 0;
        font: 700 19px/1.3 var(--sans);
    }
    p.told, p.stored {
        color: var(--ink);
        font-size: 16px;
        line-height: 1.4;
        white-space: normal;
    }
    p.stored {
        padding-top: 12px;
        border-top: 1px solid var(--line);
        color: var(--ink-soft);
    }
    .keys {
        display: flex;
        align-items: center;
        justify-content: flex-end;
        gap: 8px;
    }
    .failure {
        position: absolute;
        right: calc(max(12px, env(safe-area-inset-right)) + 44px);
        bottom: calc(max(12px, env(safe-area-inset-bottom)) + var(--strip-height) + 8px);
        max-width: 520px;
    }
    .cockpit {
        position: absolute;
        left: calc(max(12px, env(safe-area-inset-left)) + 182px);
        right: calc(max(12px, env(safe-area-inset-right)) + 44px);
        bottom: max(12px, env(safe-area-inset-bottom));
        box-sizing: border-box;
        display: flex;
        height: var(--strip-height);
    }
    .cell {
        display: flex;
        flex: none;
        flex-direction: column;
        padding: 10px 16px 11px;
        border-left: 1px solid var(--line);
    }
    .cell:first-child {
        border-left: 0;
    }
    .name {
        display: flex;
        justify-content: space-between;
        gap: 10px;
        height: 20px;
        color: var(--ink-soft);
        font-size: 14px;
        line-height: 20px;
        white-space: nowrap;
    }
    em {
        color: var(--ink);
        font-style: normal;
        font-weight: 700;
    }
    .hid {
        visibility: hidden;
    }
    .value {
        display: grid;
        flex: 1;
        grid-template-columns: 1fr auto;
        align-content: center;
        align-items: baseline;
        gap: 5px;
        font: 700 52px/1 var(--mono);
        font-variant-numeric: tabular-nums;
        letter-spacing: -0.02em;
        white-space: nowrap;
    }
    .value small {
        color: var(--ink-soft);
        font-size: 15px;
        font-weight: 400;
        letter-spacing: 0;
    }
    .cell > .obc-key {
        margin: auto 0;
    }
    .foot {
        display: block;
        height: 20px;
        color: var(--ink-soft);
        font-size: 14px;
        line-height: 20px;
        white-space: nowrap;
    }
    .again {
        padding: 0;
        border: 0;
        background: none;
        color: var(--coral);
        font: inherit;
        font-weight: 700;
        text-decoration: underline;
        text-underline-offset: 3px;
        cursor: pointer;
    }
    .again:disabled {
        color: inherit;
        font-weight: inherit;
        text-decoration: none;
        cursor: default;
    }
    .shift {
        display: flex;
        flex: 1;
        align-items: center;
        gap: 6px;
    }
    .shift .value {
        display: block;
        flex: none;
        width: 2ch;
        text-align: center;
    }
    .value.off {
        color: var(--key-off);
    }
    /* A key as low as the line of the name. */
    .auto.obc-key {
        height: 22px;
        margin-top: -2px;
        padding: 0 8px;
        font-size: 13px;
    }
    /* The keys of the keyboard that do the same, each under its key on the screen. */
    .caps {
        display: flex;
        justify-content: space-between;
        gap: 4px;
    }
    .foot.caps {
        padding: 0 8px;
    }
    kbd {
        min-width: 12px;
        font-size: 13px;
        text-align: center;
    }
    .swatch {
        display: inline-block;
        width: 10px;
        height: 10px;
        margin-right: 6px;
        border: 1px solid var(--ink);
        border-radius: 2px;
    }
    .way {
        flex: 1;
        gap: 5px;
        min-width: 0;
        padding: 9px 14px 8px;
        overflow: hidden;
    }
    p {
        display: flex;
        align-items: baseline;
        gap: 14px;
        margin: 0;
        color: var(--ink-soft);
        font-size: 14px;
        line-height: 20px;
        white-space: nowrap;
    }
    p b, p strong {
        color: var(--ink);
        font: 700 15px/20px var(--mono);
        font-variant-numeric: tabular-nums;
    }
    p small {
        font-size: 13px;
        font-weight: 400;
        word-spacing: -0.3em;
    }
    p strong {
        min-width: 6ch;
        font-size: 24px;
        line-height: 26px;
    }
    p strong small {
        font-size: 15px;
    }
    p strong b {
        font: inherit;
    }
    .total {
        gap: 10px;
    }
    .total > b {
        min-width: 7ch;
    }
    .next {
        margin-left: auto;
    }
    /* A narrower window: smaller figures, then a row of its own for the road. */
    @media (max-width: 1439px) {
        .cell {
            padding: 10px 12px 11px;
        }
        .value {
            font-size: 40px;
        }
    }
    @media (max-width: 1160px) {
        .cockpit {
            flex-wrap: wrap;
            height: auto;
        }
        .cell {
            flex: 1 0 auto;
            box-sizing: border-box;
            height: 124px;
        }
        .way {
            order: -1;
            flex: 1 0 100%;
            height: 112px;
            border-bottom: 1px solid var(--line);
            border-left: 0;
        }
    }
    @media (max-width: 940px) {
        .cell {
            padding-inline: 6px;
        }
        .value {
            font-size: 32px;
        }
        .value small {
            font-size: 13px;
        }
        .shift {
            gap: 2px;
        }
        .shift .obc-key {
            width: 32px;
        }
        .foot.caps {
            padding: 0 5px;
        }
        em span {
            display: none;
        }
    }
</style>
