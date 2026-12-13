<script lang="ts">
    import type { ComponentProps } from 'svelte';
    import Lanes from '../../lib/ui/Lanes.svelte';
    import Menu from '../../lib/ui/Menu.svelte';
    import SelectedPart from '../../lib/ui/SelectedPart.svelte';
    import Figures from '../../lib/ui/Figures.svelte';
    import { hours } from '../../lib/ui/figure';
    import Plot from './Plot.svelte';
    import RideLarge from './RideLarge.svelte';
    import { distanceTicks, fitTicks } from './ticks';
    import { townName } from '../../lib/planner/point-names';
    import type { FitSample } from '../../lib/core/fit';
    import { duration } from '../../lib/planner/editor';
    import { distanceAxis, extent, outOfStops, range, sampleAt, samplesIn, smooth, speeds, stops, thin, timeAxis } from '../../lib/ride/lines';
    import { partNumbers, type Channels, type PartNumbers, type RideClimb } from '../../lib/ride/numbers';
    import { distanceIn, formatClock, formatDistance, formatHeight, formatSpeed } from '../../lib/settings/format';
    import { settings } from '../../lib/settings/settings.svelte';

    /** The lines of the Ride page in one frame: one row for each line of the ride on its axis, with the average of the
     * line under its name and its value at the pointer after the row, or its scale while no pointer is on the rows. A
     * line with no value has no row. A drag selects a part, whose figures stand in a row under the frame; with no part,
     * a click on a climb in the elevation row selects the climb. A click on the name of a row opens its line large in a
     * window. The name of the axis beside the ticks is its switch: the distance, or the time of day, where a stop has a
     * width and the lines end at a step of more than a minute. A stop is a mark on the row of the ticks; the readout of
     * the pointer says its length. A photo is a dot on that row; a click on it opens the photo. */
    let { samples, shares, speed, channels, climbs = [], photos = [], onphoto, mark, onpoint, part, onpart, facts, exports, limits, noun }: {
        samples: FitSample[];
        /** The share of the summary line at each sample (`lineShares`). */
        shares: number[];
        /** The averages that the left card shows: the moving speed in m/s, and the sensors. */
        speed?: number;
        channels?: Channels;
        climbs?: RideClimb[];
        /** The photos of the ride: the sample of each, and its time when it has one. */
        photos?: { id: string; sample: number; time: number | null }[];
        onphoto?: (id: string) => void;
        /** The pointer, as a share of the summary line. */
        mark?: number;
        onpoint: (share: number | null) => void;
        /** The selected part, from its first to its last sample. */
        part: [number, number] | null;
        onpart: (part: [number, number] | null) => void;
        /** The numbers of the part, and the exports of the part. */
        facts?: PartNumbers;
        exports: ComponentProps<typeof Menu>['items'];
        /** The limits of the zones, for the numbers of a stretch of the large line. */
        limits: { maxHr: number | null; ftp: number | null };
        /** The word of the activity for one recording, "ride" or "hike". */
        noun: string;
    } = $props();

    type Key = 'elevation' | 'speed' | 'hr' | 'cadence' | 'power';
    /** The lines are smoothed over SMOOTH_S. A row is ROW_PX high, the elevation ELEVATION_PX. */
    const SMOOTH_S = 10, ROW_PX = 76, ELEVATION_PX = 112;
    /** The mark of a stop is at least STOP_PX wide, and the pointer is on a stop within that width. A tick of the time
     * axis has about CLOCK_PX. */
    const STOP_PX = 6, CLOCK_PX = 90;
    /** The dot of a photo is DOT_PX wide, and the pointer is on it within that width. */
    const DOT_PX = 6;

    const whole = (unit: string) => (value: number) => `${Math.round(value)} ${unit}`;
    /** `unit` and `limit` are of a line with zones (`ZoneTimes`). */
    const series: Record<Key, { label: string; color: string; format: (value: number) => string; unit?: string; limit?: string }> = {
        elevation: { label: 'Elevation', color: 'var(--ink-faint)', format: formatHeight },
        speed: { label: 'Speed', color: 'var(--speed)', format: formatSpeed },
        hr: { label: 'Heart rate', color: 'var(--heart-rate)', format: whole('bpm'), unit: 'bpm', limit: 'maximum heart rate' },
        cadence: { label: 'Cadence', color: 'var(--cadence)', format: whole('rpm') },
        power: { label: 'Power', color: 'var(--ink)', format: whole('W'), unit: 'W', limit: 'threshold power' },
    };
    const keys = Object.keys(series) as Key[];

    let on = $state<Record<Key, boolean>>({ elevation: true, speed: true, hr: true, power: true, cadence: false });
    let width = $state(0), start = $state('Start');
    let over = $state<{ x: number; row?: number | null } | null>(null);
    /** The line that shows large. */
    let large = $state<Key | null>(null);

    const axis = $derived(distanceAxis(samples));
    /** The axis is the time of day; the choice lasts as long as the page shows the ride. */
    let byTime = $state(false);
    const time = $derived(timeAxis(samples));
    const xs = $derived(byTime ? time.xs : axis.xs);
    const halts = $derived(stops(samples));
    /** The stops on the axis. */
    const found = $derived(halts.map(stop => ({ ...stop, from: xs[stop.first], to: xs[stop.last] })));
    const values = $derived<Record<Key, (number | undefined)[]>>({
        elevation: samples.map(sample => sample.elevationM),
        speed: smooth(samples, speeds(samples), SMOOTH_S),
        hr: smooth(samples, samples.map(sample => sample.hrBpm), SMOOTH_S),
        power: smooth(samples, samples.map(sample => sample.powerW), SMOOTH_S),
        // A cadence of 0 is coasting, as in the average.
        cadence: smooth(samples, samples.map(sample => sample.cadenceRpm || undefined), SMOOTH_S),
    });
    const present = $derived(keys.filter(key => values[key].some(value => value !== undefined)));
    const shown = $derived(present.filter(key => on[key]));
    const columns = $derived(Object.fromEntries(shown.map(key => [key, thin(xs, values[key], Math.max(1, Math.round(width)), byTime ? time.gaps : [])])) as Partial<Record<Key, (number | null)[]>>);
    // From the smoothed values, not from the columns: the scale of a row does not change with the width of the window.
    const ranges = $derived(Object.fromEntries(present.map(key => [key, range(values[key]) ?? { low: 0, high: 1 }])) as Partial<Record<Key, { low: number; high: number }>>);
    const averages = $derived<Partial<Record<Key, string>>>({
        ...speed !== undefined && { speed: formatSpeed(speed) },
        ...channels?.hr && { hr: series.hr.format(channels.hr.mean) },
        ...channels?.power && { power: series.power.format(channels.power.mean) },
        ...channels?.cadence && { cadence: series.cadence.format(channels.cadence.mean) },
    });

    /** The elevation row has a rule on the floor of each climb, as the elevation row of the Route page. */
    const stretches = $derived(climbs.map(climb => ({ from: xs[climb.first], to: xs[climb.last] })));
    /** The climb that is the selected part. */
    const chosen = $derived(part ? climbs.findIndex(climb => climb.first === part[0] && climb.last === part[1]) : -1);
    /** The pointer on the axis: its place in the rows when the rows gave `mark`, so that a key step shorter than the
     * gap between two samples moves it; else the sample of `mark`. */
    const pointer = $derived(mark === undefined ? undefined
        : over && shares[sampleAt(xs, over.x)] === mark ? over.x : xs[sampleAt(shares, mark)]);
    const shownPart = $derived<[number, number] | null>(part && [xs[part[0]], xs[part[1]]]);
    const partId = $props.id();
    /** The figures of the part: its ends by the distance or by the time of day, then its numbers once they are counted;
     * with its ends as times, its distance is one of them. They describe the lines to the keys. */
    const partFigures = $derived.by(() => {
        if (!part) return [];
        const tenths = (share: number) => distanceIn(share * axis.lengthM).toFixed(1);
        const ends = byTime ? { text: `${formatClock(samples[part[0]].timeS)} to ${formatClock(samples[part[1]].timeS)}`, unit: '' }
            : { text: `${tenths(axis.xs[part[0]])} to ${tenths(axis.xs[part[1]])}`, unit: settings.units };
        const sensor = (key: 'hr' | 'power') => facts?.channels[key] ? [{ label: series[key].label, text: series[key].format(facts.channels[key].mean) }] : [];
        return [{ label: 'Part', ...ends }, ...facts ? [
            ...byTime ? [{ label: 'Distance', text: formatDistance(facts.lengthM) }] : [],
            { label: 'Time moving', text: hours(facts.movingS) },
            { label: 'Climb', text: formatHeight(facts.climbM), climb: true },
            ...facts.speed === undefined ? [] : [{ label: 'Speed', text: formatSpeed(facts.speed) }],
            ...sensor('hr'), ...sensor('power'),
        ] : []];
    });
    /** The start, the end, then round distances; on the time axis the time of the start and of the end, then whole
     * times of the day. */
    const ticks = $derived.by(() => {
        if (!byTime) return fitTicks([{ at: 0, label: start }, { at: 1, label: formatDistance(axis.lengthM) }, ...distanceTicks(0, axis.lengthM, width)], width);
        const { start: first, seconds } = time, day = new Date(first * 1000);
        const step = [1, 5, 10, 15, 30, 60, 120, 240].find(minutes => seconds / 60 / minutes <= Math.max(1, width / CLOCK_PX)) ?? 480;
        const minute = day.getHours() * 60 + day.getMinutes() + day.getSeconds() / 60, whole = [];
        for (let m = Math.ceil(minute / step) * step; (m - minute) * 60 < seconds; m += step) whole.push({ at: (m - minute) * 60 / seconds, label: formatClock(first + (m - minute) * 60) });
        return fitTicks([{ at: 0, label: formatClock(first) }, { at: 1, label: formatClock(first + seconds) }, ...whole], width);
    });
    /** The left edge and the width of the mark of a stop on the axis, in pixels: around the middle of the stop. */
    const markOf = (stop: { from: number; to: number }) => {
        const wide = Math.max(STOP_PX, (stop.to - stop.from) * width);
        return { left: Math.max(0, Math.min(width - wide, (stop.from + stop.to) / 2 * width - wide / 2)), wide };
    };
    /** The stop under the pointer. */
    const stopAt = $derived.by(() => {
        if (pointer === undefined) return undefined;
        const at = pointer * width;
        return found.find(stop => { const { left, wide } = markOf(stop); return at >= left && at <= left + wide; });
    });
    /** The dots of the photos on the axis, in pixels. Photos whose dots touch are one dot, at the first of them. On the
     * time axis a photo with a time is at its time, so the photos of one stop are apart. */
    const dots = $derived.by(() => {
        const found: { id: string; left: number; count: number }[] = [];
        const places = photos.map(({ id, sample, time: taken }) => ({ id, left: (byTime && taken !== null ? (taken - time.start) / time.seconds : xs[sample]) * width }));
        for (const { id, left } of places.sort((a, b) => a.left - b.left)) {
            const last = found.at(-1);
            if (last && left - last.left < DOT_PX) last.count++;
            else found.push({ id, left, count: 1 });
        }
        return found;
    });
    /** The foot of the pointer: the place of the pointer on the axis, the length of a stop under it in whole minutes,
     * and the photos of a dot under it. */
    const foot = $derived.by(() => {
        if (pointer === undefined) return '';
        const at = pointer * width, dot = dots.find(dot => Math.abs(at - dot.left) <= DOT_PX);
        const minutes = stopAt && Math.round(stopAt.seconds / 60);
        return [byTime ? formatClock(time.start + pointer * time.seconds) : formatDistance(pointer * axis.lengthM),
            ...minutes === undefined ? [] : [`stop ${minutes < 60 ? `${minutes} min` : duration(minutes / 60)}`],
            ...dot ? [dot.count > 1 ? `${dot.count} photos` : 'photo'] : []].join(' · ');
    });
    const rowSnippets = { elevation: elevationRow, speed: speedRow, hr: hrRow, power: powerRow, cadence: cadenceRow };
    /** The value of a line at the pointer, as its row draws it. */
    const valueAt = (key: Key) => {
        const column = columns[key], value = pointer === undefined || !column?.length ? null : column[Math.min(column.length - 1, Math.floor(pointer * column.length))];
        return value == null ? undefined : series[key].format(value);
    };
    const rows = $derived(shown.map(key => ({
        label: series[key].label, note: averages[key], color: series[key].color, draw: rowSnippets[key], height: key === 'elevation' ? ELEVATION_PX : ROW_PX,
        value: valueAt(key), scale: ranges[key] && [series[key].format(ranges[key].high), series[key].format(ranges[key].low)] as [string, string],
        open: { label: `${series[key].label}, open large`, run: () => { large = key; } },
    })));

    /** The zones of a large line, its sensor and the numbers under it: of a stretch of the distance axis, else of the
     * whole ride. The stretch of the selected part is the samples of the part; any other stretch has no end in a stop,
     * as a part. */
    function largeOf(key: Key, stretch: [number, number] | null) {
        const { format, limit } = series[key];
        const inside = stretch && (part && stretch[0] === axis.xs[part[0]] && stretch[1] === axis.xs[part[1]] ? part : outOfStops(halts, samplesIn(axis.xs, stretch)));
        const facts = inside && partNumbers(samples, inside, limits);
        const whole = key === 'hr' || key === 'power' || key === 'cadence' ? channels?.[key] : undefined;
        const sensor = whole && facts ? facts.channels[key as keyof Channels] : whole;
        // The smallest and largest value of the line as it is drawn, not the range of the row, which is wider for a flat
        // line. For the speed it is the largest mean over SMOOTH_S, as the scale of its row.
        const found = extent(inside ? values[key].slice(inside[0], inside[1] + 1) : values[key]);
        const text = (value?: number) => value === undefined ? '–' : format(value);
        const numbers = key === 'elevation' ? [{ label: 'Lowest', text: text(found?.low) }, { label: 'Highest', text: text(found?.high) }]
            : key === 'speed' ? [{ label: 'Average', text: text(facts ? facts.speed : speed) }, { label: 'Highest', text: text(found?.high) }]
                : [{ label: 'Average', text: text(sensor?.mean) }, { label: 'Highest', text: text(sensor?.max) }];
        // The zones of the line are those of the whole ride, also when the stretch has no value of the sensor. A sensor
        // with no limit keeps its link to the Settings then.
        return { times: limit ? sensor ?? (whole?.zones ? undefined : whole) : undefined, numbers, zones: whole?.zones?.map(({ zone }) => zone) };
    }

    /** The samples of a part of the axis. On the distance axis a stop is one place: a part does not begin or end in
     * it, so the time of the stop is in no part by chance. */
    const partOf = ([from, to]: [number, number]): [number, number] => {
        const ends: [number, number] = [sampleAt(xs, from), sampleAt(xs, to)];
        return byTime ? ends : outOfStops(halts, ends);
    };

    /** The climb at a place of the elevation row, or of the keys, which have no row. While a part is selected, a click
     * only clears it: no climb is under the pointer, to select or to light. */
    const climbAt = (x: number, row?: number | null) =>
        !part && (row === null || shown[row ?? -1] === 'elevation') ? stretches.findIndex(climb => x >= climb.from && x <= climb.to) : -1;
    /** The climb that a click selects: it is a little darker under the pointer. */
    const hovered = $derived(over ? climbAt(over.x, over.row) : -1);

    /** With no part, a click on a climb in the elevation row, or Enter, selects the climb. Any other click, and each
     * click while a part is selected, clears the part. */
    function click(x: number, row?: number | null) {
        const index = climbAt(x, row);
        onpart(index >= 0 ? [climbs[index].first, climbs[index].last] : null);
    }

    $effect(() => {
        const first = samples[0];
        let live = true;
        start = 'Start';
        void townName([first.lon / 1e6, first.lat / 1e6]).then(name => { if (live && name) start = name; });
        return () => { live = false; };
    });
</script>

{#snippet plot(key: Key)}
    <div class="plot" class:ground={key === 'elevation'}>
        <Plot columns={columns[key] ?? []} low={ranges[key]?.low ?? 0} high={ranges[key]?.high ?? 1} color={series[key].color} area={key === 'elevation'}
            climbs={key === 'elevation' ? stretches : []}
            lit={chosen >= 0 ? chosen : undefined} hover={key === 'elevation' && hovered >= 0 ? hovered : undefined} format={series[key].format} bind:width />
    </div>
{/snippet}
{#snippet elevationRow()}{@render plot('elevation')}{/snippet}
{#snippet speedRow()}{@render plot('speed')}{/snippet}
{#snippet hrRow()}{@render plot('hr')}{/snippet}
{#snippet powerRow()}{@render plot('power')}{/snippet}
{#snippet cadenceRow()}{@render plot('cadence')}{/snippet}

{#snippet chip()}{foot}{/snippet}

{#snippet marks()}
    {#each found as stop (stop.first)}
        {@const { left, wide } = markOf(stop)}
        <b class="stop" style:left={`${left}px`} style:width={`${wide}px`}></b>
    {/each}
    {#each dots as dot (dot.id)}
        <button type="button" class="photo" style:left={`${dot.left}px`} aria-label={dot.count > 1 ? `${dot.count} photos` : 'Photo'} onclick={() => onphoto?.(dot.id)}></button>
    {/each}
{/snippet}

{#snippet corner()}
    <button type="button" class="axis" aria-label={byTime ? 'Time axis, change to distance' : 'Distance axis, change to time'} onclick={() => { byTime = !byTime; }}>
        {byTime ? 'Time' : 'Distance'}<svg viewBox="0 0 14 14" aria-hidden="true"><path d="M2 5h9M8.5 2.5 11 5 8.5 7.5M12 9.5H3M5.5 7 3 9.5 5.5 12" /></svg>
    </button>
{/snippet}

{#snippet header()}
    <div class="chips" role="group" aria-label="Shown lines">
        {#each present as key (key)}
            <button type="button" class="obc-key obc-small obc-lamp" aria-pressed={on[key]} onclick={() => on[key] = !on[key]}>{series[key].label}</button>
        {/each}
    </div>
{/snippet}

{#snippet partKeys()}<Menu label="Export this part" icon="share" buttonClass="obc-key obc-small" items={exports} />{/snippet}
{#snippet figures()}<Figures figures={partFigures} small />{/snippet}

{#if large}
    {@const key = large}
    <RideLarge title={series[key].label} color={series[key].color} format={series[key].format} xs={axis.xs} lengthM={axis.lengthM} values={values[key]}
        of={stretch => largeOf(key, stretch)} unit={series[key].unit} missing={series[key].limit} grades={key === 'elevation'}
        part={part && [axis.xs[part[0]], axis.xs[part[1]]]} {start} {noun} onClose={() => large = null} />
{/if}

<div class="lines" style:cursor={hovered >= 0 ? 'pointer' : undefined}>
    <Lanes label="Lines" {rows} {ticks} {header} {pointer} {chip} part={shownPart} onclick={click} {corner} {marks}
        onpointer={(x, row) => { over = x === null ? null : { x, row }; onpoint(x === null ? null : shares[sampleAt(xs, x)]); }}
        onpart={next => onpart(next && partOf(next))} describedby={part ? partId : undefined} />
    {#if part}<SelectedPart id={partId} row clear={`Whole ${noun}`} onclear={() => onpart(null)} {figures} keys={partKeys} />{/if}
</div>

<style>
    .lines {
        display: flex;
        flex-direction: column;
        gap: 10px;
    }
    /* The line keeps clear of the lines of its row; the ground of the elevation reaches the floor. */
    .plot {
        height: 100%;
        padding: 8px 0;
    }
    .plot.ground {
        padding-bottom: 0;
    }
    /* The name of the axis looks as the name of a row, and is a button as that name is. */
    .axis {
        display: flex;
        gap: 5px;
        align-items: center;
        margin: -3px -6px;
        padding: 3px 6px;
        border: 0;
        border-radius: var(--radius-control);
        background: none;
        color: var(--ink-soft);
        font-size: 12px;
        line-height: 16px;
        transition: background-color var(--tint) var(--arrive);
    }
    .axis svg {
        width: 11px;
        height: 11px;
        fill: none;
        stroke: var(--ink-faint);
        stroke-width: 1.4;
        stroke-linecap: round;
        stroke-linejoin: round;
    }
    .axis:hover {
        background: var(--tan-1);
        color: var(--ink);
    }
    .axis:hover svg {
        stroke: var(--ink);
    }
    /* On the axis, over the ticks. */
    .stop {
        position: absolute;
        top: 1px;
        height: 3px;
        border-radius: 2px;
        background: var(--ink-soft);
    }
    /* A dot on the line of the stops. Its box is larger than the dot, for the pointer; the edge in the colour of the
     * panel keeps a dot apart from the mark of a stop under it. */
    .photo {
        position: absolute;
        top: -5px;
        width: 16px;
        height: 16px;
        margin-left: -8px;
        padding: 0;
        border: 0;
        background: none;
    }
    .photo::after {
        display: block;
        width: 6px;
        height: 6px;
        margin: auto;
        border-radius: 50%;
        background: var(--ink-soft);
        box-shadow: 0 0 0 1.5px var(--panel);
        content: '';
    }
    .photo:hover::after, .photo:focus-visible::after {
        background: var(--ink);
    }
    .photo:focus-visible {
        border-radius: 50%;
        outline: 2px solid var(--ink-soft);
    }
    .chips {
        display: flex;
        flex-wrap: wrap;
        gap: 6px;
    }
    @media (max-width: 760px) {
        .plot {
            padding-top: 4px;
        }
    }
</style>
