<script lang="ts">
    import { untrack } from 'svelte';
    import { appearance } from '../../lib/theme.svelte';
    import { COUNT_S } from '../../lib/trailview/ride/leader';
    import type { RideSession, Training } from '../../lib/trailview/ride/session.svelte';
    import { clockText, moment, onZone, spanText, zoneColour, type Moment } from './workout';

    /** What the workout asks now, to read from the saddle: the watts and what is left of the part, the rider against the
     * target, and the rounds. Each place has a fixed box, so that nothing moves when a digit or the part changes. What
     * changes goes by CSS on `transform` and `opacity`; the tab and the three fills take one value per drawn frame, and only
     * when it is another one. */
    let { session, training }: { session: RideSession; training: Training } = $props();

    /** The track shows the watts from this share under the target to as much over it. Its slot holds SLOT of it. */
    const REACH = 0.6, SLOT = 20, EDGE = 8;
    /** The tab follows the watts by this share of the way each frame. */
    const FOLLOW = 0.3;
    /** Outside this share of the target, chevrons point to it. */
    const FAR = 0.13;

    const plan = $derived(training.plan), test = $derived(plan.id === 'ramp');
    let now = $state.raw<Moment | undefined>(untrack(() => training.over ? undefined : moment(training, session.now.watts)));
    /** What the plate shows in words changes with these, and with nothing else. */
    const words = (m: Moment | undefined) => m && [m.kind, m.label, m.watts, m.round, m.on, Math.ceil(m.left)].join();

    let tab: HTMLElement | undefined = $state(), rest: HTMLElement, fills: HTMLElement[] = $state([]);
    let place = 50;
    const put = (element: HTMLElement | undefined, transform: string) => {
        if (element && element.style.transform !== transform) element.style.transform = transform;
    };
    const aim = (m: Moment, watts: number) => m.kind !== 'work' ? EDGE : m.on && !m.limit ? 50 : Math.max(EDGE, Math.min(100 - EDGE, 50 + (watts / (m.watts || 1) - 1) / REACH * 50));

    function draw(next: Training, watts: number) {
        const m = next.over ? undefined : moment(next, watts);
        if (words(m) !== words(now)) now = m;
        if (!m) return;
        place += (aim(m, watts) - place) * FOLLOW;
        put(tab, `translateX(${place.toFixed(1)}%)`);
        put(rest, `scaleX(${m.kind === 'work' ? 0 : m.rest.toFixed(3)})`);
        fills.forEach((fill, i) => put(fill, `scaleX(${i + 1 < m.round ? 1 : i + 1 === m.round ? m.share.toFixed(3) : 0})`));
    }
    $effect(() => {
        session.onFrame = draw;
        return () => session.onFrame = undefined;
    });
    // A part that the rider skips while standing, with no frame to show it. Only a new `training` may draw here: it is older
    // than what the frames have drawn since.
    $effect(() => {
        const next = training;
        untrack(() => draw(next, session.now.watts));
    });

    const works = $derived(now?.kind === 'work'), locks = $derived(works && now!.on && !now!.limit);
    const digits = $derived([...String(now?.watts ?? 0).padStart(3)]);
    const off = $derived(works && now!.watts ? session.now.watts / now!.watts - 1 : 0);
    const next = $derived(plan.parts.slice(training.part + 1).find(part => part.effort !== 'rest'));
    const skips = $derived(plan.parts[training.part]?.round ? 'End this round' : training.part ? 'Skip this part' : 'Skip the warm-up');
    const said = $derived(!now ? '' : now.kind !== 'work' ? now.kind === 'rest' ? 'Roll easy' : `${now.label}${now.watts ? ` ${now.watts} watts` : ''}${now.kind === 'ready' ? ` in ${COUNT_S} seconds` : ''}` : `${now.watts} watts. ${now.on ? 'On target' : off < 0 ? 'Under the target' : 'Over the target'}`);
</script>

<div class="task obc-float" role="group" aria-label="The workout" style:--zone={zoneColour(now?.effort ?? 'rest')} style:color={works ? onZone(now!.effort, appearance.dark) : undefined}>
    <i class="rest" bind:this={rest}></i><i class="sweep" class:over={works}></i>
    {#if now}
        <div class="top" aria-hidden="true">
            <div class="what">
                <span class="label">{now.label}</span>
                <div class="big" class:away={now.watts === undefined}>
                    {#each digits as digit, i (i)}<span class="digit"><b style:transform={`translateY(${digit === ' ' ? 60 : -60 * +digit}px)`} style:transition-delay={`${i * 40}ms`}>0<br />1<br />2<br />3<br />4<br />5<br />6<br />7<br />8<br />9</b></span>{/each}<small>W</small>
                </div>
                <div class="big word" class:away={now.watts !== undefined}>Easy</div>
            </div>
            <div class="time">
                <span class="label">{now.kind === 'ready' ? 'In' : 'Left'}</span>
                {#if now.kind === 'ready'}{#key Math.ceil(now.left)}<strong class="beat">{Math.max(1, Math.ceil(now.left))}</strong>{/key}
                {:else}<strong>{clockText(Math.ceil(now.left))}</strong>{/if}
            </div>
        </div>
        <!-- No status: a screen reader would say each second. -->
        <span class="visually-hidden">{now.kind === 'ready' ? 'Starts in' : 'Time left'} {clockText(Math.ceil(now.left))}</span>
        <div class="middle" aria-hidden="true">
            <div class="track" class:away={!works}>
                <i class="slot" style:left={`${now.limit ? 0 : 50 - SLOT / 2}%`} style:right={`${50 - SLOT / 2}%`}></i>
                <i class="lock" class:away={!locks} style:left={`${50 - SLOT / 2}%`} style:right={`${50 - SLOT / 2}%`}></i>
                <div class="tab" bind:this={tab}>
                    <span class:locks class:on={works && now.on}>{session.now.watts}</span>
                    {#if works && !now.on && Math.abs(off) > FAR}<svg class:less={off > 0} viewBox="0 0 44 20"><path d="M4 4l7 6-7 6" /><path d="M18 4l7 6-7 6" /><path d="M32 4l7 6-7 6" /></svg>{/if}
                </div>
            </div>
            <span class="next" class:away={works}>{#if next}Then {spanText(next.seconds)} {next.effort === 'easy' && !plan.test ? 'up to' : 'at'} {next.watts}&nbsp;W{:else}{plan.test ? 'End the ride to see your threshold' : 'That was the last one'}{/if}</span>
        </div>
        <div class="foot">
            {#if test}<span class="count">{training.rounds.length ? `Minute ${training.rounds.at(-1)!.number}` : 'Warm-up'}</span>
            {:else}
                {#each { length: plan.rounds } as _, i (i)}<i class="pip" class:hop={now.kind === 'done' && now.round === i + 1} aria-hidden="true"><b bind:this={fills[i]}></b></i>{/each}
                {#if plan.rounds > 1}<span class="count">{Math.max(1, now.round)} of {plan.rounds}</span>{/if}
            {/if}
            <button type="button" aria-label={skips} title={skips} onclick={() => session.skip()}><svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true"><path d="M6 5.5 14.5 12 6 18.5ZM18 5v14" /></svg></button>
        </div>
    {:else}
        <div class="end"><strong>{plan.test ? 'Test done' : 'Done'}</strong><span>{plan.test ? 'End the ride to see your threshold.' : 'Ride on as long as you like.'}</span></div>
    {/if}
    <span class="visually-hidden" role="status">{said}</span>
</div>

<style>
    .task {
        position: relative;
        box-sizing: border-box;
        width: 600px;
        max-width: 100%;
        overflow: hidden;
        padding: 12px 20px 11px;
        font-variant-numeric: tabular-nums;
        white-space: nowrap;
        transition: color 200ms linear;
        /* The fills change each frame: they stay out of the page's layout. */
        contain: layout paint style;
    }
    .task > :not(i, .visually-hidden) {
        position: relative;
    }
    .rest, .sweep {
        position: absolute;
        inset: 0;
        transform-origin: 0 0;
    }
    .rest {
        background: var(--tan-1);
    }
    .sweep {
        background: var(--zone);
        opacity: 0;
        transform: scaleX(0);
        transition: transform 420ms var(--arrive), opacity 160ms linear 200ms;
    }
    .sweep.over {
        opacity: 1;
        transform: none;
        transition: transform 420ms var(--arrive), opacity 0ms;
    }
    .top {
        display: flex;
        gap: 20px;
        height: 84px;
    }
    .what {
        position: relative;
        flex: 1;
    }
    .label {
        display: block;
        font-size: 18px;
        font-weight: 600;
        line-height: 22px;
    }
    .big {
        position: absolute;
        top: 22px;
        left: 0;
        display: flex;
        height: 60px;
        font: 700 62px/60px var(--mono);
        letter-spacing: -0.03em;
        transition: transform 320ms var(--arrive), opacity 200ms linear;
    }
    .big.word {
        font-family: var(--sans);
        font-weight: 800;
        letter-spacing: -0.01em;
    }
    .big small {
        margin-left: 12px;
        font-size: 26px;
        font-weight: 400;
    }
    .big.away {
        opacity: 0;
        transform: translateY(10px);
    }
    .digit {
        display: block;
        height: 60px;
        overflow: hidden;
    }
    .digit b {
        display: block;
        transition: transform 460ms var(--arrive);
    }
    .time {
        text-align: right;
    }
    .time strong {
        display: block;
        font: 700 46px/60px var(--mono);
        letter-spacing: -0.03em;
        transform-origin: 100% 55%;
    }
    .beat {
        animation: beat 420ms var(--arrive);
    }
    .middle {
        position: relative;
        height: 46px;
        margin: 8px 0 0;
    }
    .track, .next {
        position: absolute;
        inset: 0;
        transition: opacity 160ms linear;
    }
    .away {
        opacity: 0;
    }
    .track {
        overflow: hidden;
        border: 1.5px solid var(--ink);
        border-radius: 5px;
        background: var(--panel);
        color: var(--ink);
    }
    .slot {
        position: absolute;
        inset-block: 0;
        border-inline: 2px solid var(--ink);
        background: var(--tan-2);
    }
    .lock {
        position: absolute;
        inset-block: 0;
        background: var(--ink);
        transition: opacity 120ms linear;
    }
    .lock:not(.away) {
        animation: lock 320ms var(--arrive);
    }
    /* As wide as the track, so that a percentage of its own width is one of the track. */
    .tab {
        position: absolute;
        inset: 4px 0;
        transform: translateX(50%);
        will-change: transform;
    }
    .tab span {
        position: absolute;
        inset-block: 0;
        left: 0;
        box-sizing: border-box;
        width: 84px;
        margin-left: -42px;
        border: 1.5px solid var(--ink);
        border-radius: 4px;
        background: var(--panel);
        font: 700 24px/33px var(--mono);
        text-align: center;
        transition: background-color 120ms linear, color 120ms linear;
    }
    .tab span.on {
        background: var(--ink);
        color: var(--panel);
    }
    .tab span.locks {
        border-color: transparent;
        background: none;
    }
    .tab svg {
        position: absolute;
        top: calc(50% - 10px);
        left: 52px;
        width: 44px;
        height: 20px;
        fill: none;
        stroke: var(--ink);
        stroke-width: 3;
        stroke-linecap: round;
        stroke-linejoin: round;
    }
    .tab svg.less {
        left: -96px;
        transform: scaleX(-1);
    }
    .tab path {
        animation: push 700ms linear 2;
    }
    .tab path:nth-child(2) {
        animation-delay: 120ms;
    }
    .tab path:nth-child(3) {
        animation-delay: 240ms;
    }
    .next {
        font-size: 20px;
        line-height: 46px;
    }
    .foot {
        display: flex;
        align-items: center;
        gap: 5px;
        height: 26px;
        margin-top: 6px;
        font-size: 16px;
        font-weight: 600;
    }
    .pip {
        flex: 1;
        box-sizing: border-box;
        height: 10px;
        overflow: hidden;
        border: 1.5px solid currentColor;
        border-radius: 3px;
    }
    .pip b {
        display: block;
        height: 100%;
        background: currentColor;
        transform: scaleX(0);
        transform-origin: 0 0;
    }
    .pip.hop {
        animation: hop 420ms var(--arrive);
    }
    .count {
        min-width: 52px;
        margin: 0 auto 0 5px;
        text-align: right;
    }
    button {
        display: grid;
        place-items: center;
        width: 34px;
        height: 30px;
        margin: 0 -8px 0 2px;
        padding: 0;
        border: 0;
        border-radius: 5px;
        background: none;
        color: inherit;
        cursor: pointer;
    }
    button:hover {
        background: color-mix(in srgb, currentColor 14%, transparent);
    }
    button:focus-visible {
        outline: 2px solid currentColor;
        outline-offset: -2px;
    }
    button svg {
        fill: none;
        stroke: currentColor;
        stroke-width: 2;
        stroke-linejoin: round;
        stroke-linecap: round;
    }
    .end {
        display: flex;
        align-items: baseline;
        gap: 18px;
        font-size: 18px;
    }
    .end strong {
        font: 800 34px/1.2 var(--sans);
    }
    @keyframes beat {
        from { transform: scale(1.28); }
    }
    @keyframes lock {
        from { transform: scale(0.9, 1.1); }
        60% { transform: scale(1.03, 0.98); }
    }
    @keyframes hop {
        40% { transform: scaleY(1.7); }
    }
    @keyframes push {
        0%, 60%, to { opacity: 0.25; }
        25% { opacity: 1; }
    }
    @media (max-width: 640px) {
        .big { font-size: 48px; }
        .time strong { font-size: 36px; }
        .next { font-size: 17px; }
    }
    @media (prefers-reduced-motion: reduce) {
        .task, .task * {
            animation: none;
            transition: none;
        }
    }
</style>
