<script lang="ts">
    import { onDestroy, tick } from 'svelte';
    import Icon from '../../lib/ui/Icon.svelte';
    import DateStepper from './DateStepper.svelte';
    import Switch from '../../lib/ui/Switch.svelte';
    import type { Overlays } from '../../lib/trailview/names';
    import Segmented from '../../lib/ui/Segmented.svelte';
    import { drop } from '../../lib/ui/motion';
    import { clock, daylight } from '../../lib/planner/solar';
    import { TIME_ZONE, today, type View, type Weather } from '../../lib/trailview/view';

    type Conditions = Pick<View, 'date' | 'time' | 'weather'>;
    let { view, onChange, onOverlays }: {
        view: View;
        onChange: (change: Partial<Conditions>) => void;
        onOverlays: (options: Overlays) => void;
    } = $props();

    const defaults: Overlays = { peaks: 'point', towns: true, poi: true };
    let overlays = $state.raw(defaults);
    let saved = defaults;
    const visible = $derived(overlays.peaks !== 'off' || overlays.towns || overlays.poi);
    $effect(() => { onOverlays(overlays); });
    function toggleAll() {
        if (visible) {
            saved = overlays;
            overlays = { peaks: 'off', towns: false, poi: false };
        } else overlays = saved;
    }

    const WEATHER: { value: Weather; label: string; icon: string }[] = [
        { value: 'sunny', label: 'Sunny', icon: 'sun' },
        { value: 'cloudy', label: 'Cloudy', icon: 'weather' },
        { value: 'rainy', label: 'Rainy', icon: 'rain' },
    ];

    let open = $state(false);
    let root: HTMLElement;
    let chip: HTMLButtonElement;
    let card = $state<HTMLElement>();
    // The view changes at each frame of a walk; these values change only when they differ.
    const date = $derived(view.date), time = $derived(view.time);
    // A walk moves the sun times by seconds: they follow the eye to the hundredth of a degree.
    const lon = $derived(Math.round(view.lon * 100) / 100), lat = $derived(Math.round(view.lat * 100) / 100);
    const day = $derived(new Date(date).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', timeZone: 'UTC' }));
    const span = $derived(daylight([lon, lat], date, TIME_ZONE));
    /** Below this width of the screen the card takes its short words: the month of the day. */
    const NARROW_PX = 375;
    let innerWidth = $state(1440);
    // The track is night before sunrise and after sunset, day between, with 30 minutes of twilight at each edge.
    const track = $derived.by(() => {
        if (!span) return 'var(--water)';
        const at = (minute: number) => `${(minute / 1440 * 100).toFixed(2)}%`;
        const [rise, set] = span;
        return `linear-gradient(90deg, var(--water) ${at(rise - 15)}, var(--amber) ${at(rise + 15)}, var(--amber) ${at(set - 15)}, var(--water) ${at(set + 15)})`;
    });

    /** Passes on the last value at most once per `ms`; flush() passes a waiting value on at once. */
    function throttle<T>(ms: number, send: (value: T) => void) {
        let timer: ReturnType<typeof setTimeout> | undefined, last: T;
        const flush = () => {
            if (timer === undefined) return;
            clearTimeout(timer);
            timer = undefined;
            send(last);
        };
        onDestroy(() => clearTimeout(timer));
        return { set: (value: T) => { last = value; timer ??= setTimeout(flush, ms); }, flush };
    }

    // The slider and the day stepper move drafts. The view takes the time at most every 100 ms, as the layer date
    // bar does, and the day at most every 300 ms: a new date rebuilds every ground page.
    const minutes = (time: string) => Number(time.slice(0, 2)) * 60 + Number(time.slice(3, 5));
    let draft = $state(720);
    $effect(() => { draft = minutes(time); });
    let draftDay = $derived(date);
    const dayText = (month: 'long' | 'short') => new Date(draftDay).toLocaleDateString('en-GB', { day: 'numeric', month, year: 'numeric', timeZone: 'UTC' });
    const longDay = $derived(dayText('long'));
    const sendTime = throttle(100, (time: string) => onChange({ time }));
    const sendDay = throttle(300, (date: string) => onChange({ date }));
    function pick(day: string) {
        draftDay = day;
        sendDay.set(day);
    }

    async function show() {
        open = true;
        await tick();
        card?.querySelector<HTMLElement>('button')?.focus();
    }
    function hide() {
        open = false;
        chip.focus();
    }
</script>

<svelte:window bind:innerWidth onpointerdown={(event) => { if (open && !root.contains(event.target as Node)) open = false; }} />

<!-- Keys in the card stop here: the engine reads the arrow keys on `window`. An Escape whose default runs closes the window. -->
<div class="conditions" bind:this={root} role="presentation" onkeydown={(event) => {
    if (open && event.key === 'Escape') {
        event.preventDefault();
        event.stopPropagation();
        hide();
    } else if (card?.contains(event.target as Node)) event.stopPropagation();
}}>
    <button type="button" class="chip obc-key" bind:this={chip} aria-expanded={open} aria-controls="trailview-conditions"
        aria-label={`${day}, ${time}, ${view.weather}. Change the day, time, weather and overlays`} onclick={() => open ? hide() : show()}>
        <Icon name={WEATHER.find(weather => weather.value === view.weather)?.icon} />{day} · {time}<Icon name={open ? 'up' : 'down'} size={14} />
    </button>
    {#if open}
        <div class="card obc-float" id="trailview-conditions" role="group" aria-label="Day, time, weather and overlays" bind:this={card} in:drop out:drop={{ leave: true }}>
            <section aria-label="Day">
                <div class="head">
                    <h3>Date</h3>
                    <button type="button" class="obc-key obc-small obc-quiet" aria-disabled={draftDay === today()} onclick={() => { if (draftDay !== today()) pick(today()); }}>Today</button>
                </div>
                <DateStepper date={draftDay} text={innerWidth < NARROW_PX ? dayText('short') : longDay} label={`Day: ${longDay}. Choose a day`} below months onDate={pick} />
            </section>
            <section>
                <label class="head" for="trailview-time"><span>Time</span><strong>{clock(draft)}</strong></label>
                <input id="trailview-time" type="range" min="0" max="1435" step="5" bind:value={draft} aria-valuetext={clock(draft)} style:--track={track}
                    oninput={() => sendTime.set(clock(draft))} onchange={sendTime.flush} />
            </section>
            <section class="weather" aria-label="Weather">
                <h3>Weather</h3>
                <Segmented label="Weather" options={WEATHER} value={view.weather} onChange={(weather) => onChange({ weather })} />
            </section>
            <section class="overlays" aria-label="Overlays">
                <div class="head">
                    <h3>Overlays</h3>
                    <button type="button" class="obc-key obc-small obc-quiet" onclick={toggleAll}>{visible ? 'Hide all' : 'Restore'}</button>
                </div>
                <div class="peaks">
                    Peaks &amp; passes
                    <Segmented compact label="Peaks & passes" value={overlays.peaks} onChange={peaks => overlays = { ...overlays, peaks }}
                        options={[{ value: 'off', label: 'Off' }, { value: 'point', label: 'Point' }, { value: 'rest', label: 'At rest' }]} />
                </div>
                <Switch label="Towns & lakes" bind:checked={() => overlays.towns, towns => overlays = { ...overlays, towns }} />
                <Switch label="Points of interest" bind:checked={() => overlays.poi, poi => overlays = { ...overlays, poi }} />
            </section>
        </div>
    {/if}
</div>

<style>
    .chip {
        position: absolute;
        top: max(12px, env(safe-area-inset-top));
        left: max(12px, env(safe-area-inset-left));
        font-variant-numeric: tabular-nums;
    }
    .card {
        position: absolute;
        top: calc(max(12px, env(safe-area-inset-top)) + 46px);
        left: max(12px, env(safe-area-inset-left));
        display: flex;
        flex-direction: column;
        gap: 16px;
        z-index: 2;
        width: 358px;
        max-height: calc(100% - max(12px, env(safe-area-inset-top)) - max(12px, env(safe-area-inset-bottom)) - 46px);
        overflow: auto;
        overscroll-behavior: contain;
        box-sizing: border-box;
        padding: 16px;
        font-size: 14px;
    }
    section {
        display: flex;
        flex-direction: column;
        gap: 6px;
    }
    h3,
    .head span {
        margin: 0;
        color: var(--ink-soft);
        font: 13px var(--sans);
    }
    .overlays {
        padding-top: 8px;
        border-top: 1px solid var(--line);
    }
    .peaks {
        display: flex;
        align-items: center;
        justify-content: space-between;
        flex-wrap: wrap;
        gap: 8px;
        padding-bottom: 4px;
    }
    .peaks :global(.obc-key) {
        padding: 0 9px;
        flex: auto;
    }
    .head {
        display: flex;
        justify-content: space-between;
        align-items: center;
    }
    .head:has(button) {
        margin: -6px -6px -4px 0;
    }
    .head strong {
        font: 700 14px var(--mono);
        font-variant-numeric: tabular-nums;
    }
    input {
        width: 100%;
        height: 24px;
        margin: 0;
        background: none;
        cursor: pointer;
        appearance: none;
        -webkit-appearance: none;
    }
    input::-webkit-slider-runnable-track {
        height: 6px;
        border-radius: 3px;
        background: var(--track);
    }
    input::-moz-range-track {
        height: 6px;
        border-radius: 3px;
        background: var(--track);
    }
    input::-webkit-slider-thumb {
        -webkit-appearance: none;
        box-sizing: border-box;
        width: 18px;
        height: 18px;
        margin-top: -6px;
        border: 2px solid var(--ink);
        border-radius: 50%;
        background: var(--panel);
    }
    input::-moz-range-thumb {
        box-sizing: border-box;
        width: 18px;
        height: 18px;
        border: 2px solid var(--ink);
        border-radius: 50%;
        background: var(--panel);
    }
    input:focus-visible {
        outline: 2px solid var(--ink);
        outline-offset: 2px;
    }
    @media (max-width: 760px) {
        .card {
            right: max(12px, env(safe-area-inset-right));
            width: auto;
            max-width: 358px;
        }
    }
    @media (max-width: 374px) {
        .card { padding: 12px; }
        .peaks :global(.segmented) { flex: 1 0 auto; }
        .weather :global(.obc-key) {
            padding: 0 8px;
        }
    }
</style>
