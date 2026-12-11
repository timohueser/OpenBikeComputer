<script lang="ts">
    import Icon from '../lib/ui/Icon.svelte';
    import Menu from '../lib/ui/Menu.svelte';
    import Segmented from '../lib/ui/Segmented.svelte';
    import Window from '../lib/ui/Window.svelte';
    import Detail from '../components/route/Detail.svelte';
    import AddPhotos from '../components/route/AddPhotos.svelte';
    import Figures from '../lib/ui/Figures.svelte';
    import { hours } from '../lib/ui/figure';
    import Photos from '../components/route/Photos.svelte';
    import Picture from '../components/route/Picture.svelte';
    import RideLines from '../components/route/RideLines.svelte';
    import Share from '../components/route/Share.svelte';
    import ZoneTimes from '../components/route/ZoneTimes.svelte';
    import { download } from '../components/route/download';
    import { writeFitRide, type FitSample } from '../lib/core/fit';
    import { writeGpx } from '../lib/core/gpx';
    import type { RideRecord } from '../lib/library/records';
    import type { Library } from '../lib/library/store';
    import { lineCoordinates } from '../lib/library/summary';
    import { townName } from '../lib/planner/point-names';
    import { capital } from '../lib/format';
    import { ridingProfiles, wordsOf } from '../lib/planner/riding-profiles';
    import { rideAgain } from '../lib/ride/again';
    import { distanceAxis, lineShares, slice } from '../lib/ride/lines';
    import { channels, movingSpeed, partNumbers, rideClimbs, rideCsv, type PartNumbers, type RideClimb } from '../lib/ride/numbers';
    import { photoSample } from '../lib/ride/photos';
    import { fitSport, ridePoints, rideSamples } from '../lib/ride/samples';
    import { router } from '../lib/router.svelte';
    import { RECORDED } from '../lib/routes';
    import { distanceIn, formatAlong, formatClock, formatDistance, formatHeight, formatPercent, formatSpeed } from '../lib/settings/format';
    import { settings } from '../lib/settings/settings.svelte';

    let { library, active }: { library: Library; active: boolean } = $props();

    const key = $derived(router.id ?? '');
    let record = $state.raw<RideRecord | null>();
    /** The source file and its samples; null when the file cannot be read. */
    let source = $state.raw<{ file: Blob; samples: FitSample[] } | null>();
    /** The pointer, as a share of the summary line from 0 to 1. */
    let share = $state<number>();
    let deleting = $state(false), sharing = $state(false), failure = $state('');
    /** The selected part, from its first to its last sample, and its numbers. A drag changes the part with each move:
     * the numbers follow PART_MS after the last one. */
    let part = $state.raw<[number, number] | null>(null), partFacts = $state.raw<PartNumbers>();
    const PART_MS = 120;
    /** The photos of the ride in its order: the address of the small picture, the sample of the place, and the time
     * when the photo has one. */
    let photos = $state.raw<{ id: string; url: string; sample: number; time: number | null }[]>([]);
    /** The files that the window "Add photos" reads, and the photo that the photo window opens with. */
    let chosen = $state.raw<File[]>(), opened = $state<string>();
    let picker = $state<HTMLInputElement>(), dropping = $state(false);
    /** The sensor whose time in each zone shows. */
    let zoneSensor = $state<'hr' | 'power'>('hr');

    const summary = $derived(record?.summary);
    const samples = $derived(source?.samples);
    // The values that the ride brought, else those of the rider now.
    const limits = $derived({ maxHr: record?.maxHr ?? settings.maxHr?.value ?? null, ftp: record?.ftp ?? settings.ftp?.value ?? null });
    const numbers = $derived(samples && channels(samples, limits));
    const shares = $derived(samples && summary && lineShares(samples, lineCoordinates(summary)));
    /** The part, as shares of the summary line. */
    const lit = $derived<[number, number] | null>(part && shares ? [shares[part[0]], shares[part[1]]] : null);
    const climbs = $derived(samples && rideClimbs(samples));
    const speed = $derived(samples && movingSpeed(samples));
    const date = $derived(summary && new Date(summary.start * 1000).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric' }));
    const bike = $derived(summary && ridingProfiles[summary.bike]);
    const noun = $derived(wordsOf(summary?.bike).one);
    const marks = $derived(shares ? photos.map(({ id, url, sample }) => ({ id, url, share: shares[sample] })) : []);
    /** For the photo window: the place of each photo on the distance axis, and its time of day. */
    const listed = $derived.by(() => {
        if (!samples) return [];
        const { xs, lengthM } = distanceAxis(samples);
        return photos.map(({ id, url, sample, time }) => ({ id, url, text: [formatAlong(xs[sample] * lengthM), ...time === null ? [] : [formatClock(time)]].join(' · ') }));
    });
    /** The sensors with zones, and the one that shows: the zones of the part while a part is selected. */
    const sensors = { hr: { label: 'Heart rate', unit: 'bpm', missing: 'maximum heart rate' }, power: { label: 'Power', unit: 'W', missing: 'threshold power' } };
    const zoned = $derived((['hr', 'power'] as const).filter(sensor => numbers?.[sensor]));
    const zoneShown = $derived(zoned.includes(zoneSensor) ? zoneSensor : zoned[0]);
    const zoneChannel = $derived(zoneShown && (part && partFacts?.channels[zoneShown] || numbers?.[zoneShown]));

    // The record loads again after each write of this ride, the file only for a new key.
    $effect(() => {
        const target = key;
        let live = true, reading = false;
        record = source = undefined;
        [share, deleting, sharing, failure, part, chosen, opened] = [undefined, false, false, '', null, undefined, undefined];
        const load = async () => {
            const ride = await library.ride(target);
            if (!live) return;
            record = ride ?? null;
            if (!ride || reading) return;
            reading = true;
            const file = await library.rideFile(target);
            const read = file && await rideSamples(ride, file).catch(() => undefined);
            if (live) source = file && read?.length ? { file, samples: read } : null;
        };
        void load();
        const stop = library.onChange((store, changed) => { if (store === 'rides' && changed === target) void load(); });
        return () => { live = false; stop(); };
    });

    $effect(() => {
        const [range, read, zones] = [part, samples, limits];
        if (!range || !read) return void (partFacts = undefined);
        const timer = setTimeout(() => { partFacts = partNumbers(read, range, zones); }, PART_MS);
        return () => clearTimeout(timer);
    });

    // The photos load again after each photo that this tab adds or removes. A small picture keeps its address while
    // its photo is in the list.
    $effect(() => {
        const target = key, read = samples, urls = new Map<string, string>();
        if (!read) return void (photos = []);
        let live = true;
        const load = async () => {
            const records = await library.photos(target);
            if (!live) return;
            const next = records.flatMap(record => {
                const sample = photoSample(read, record);
                if (sample === undefined) return [];
                if (!urls.has(record.id)) urls.set(record.id, URL.createObjectURL(record.small));
                return [{ id: record.id, url: urls.get(record.id)!, sample, time: record.time }];
            }).sort((a, b) => a.sample - b.sample || (a.time ?? 0) - (b.time ?? 0));
            for (const [id, url] of urls) {
                if (next.some(photo => photo.id === id)) continue;
                URL.revokeObjectURL(url);
                urls.delete(id);
            }
            photos = next;
        };
        void load();
        const stop = library.onChange(store => { if (store === 'photos') void load(); });
        return () => { live = false; stop(); urls.forEach(url => URL.revokeObjectURL(url)); };
    });

    /** A drag of files while the page shows. The page takes each one, so the browser never opens a dropped file in
     * place of the app; it adds the files only with a ride that is read and with no window open. */
    function filesOver(event: DragEvent) {
        if (!active || !event.dataTransfer?.types.includes('Files')) return false;
        event.preventDefault();
        return !!samples && !document.querySelector('dialog:modal');
    }

    function drop(event: DragEvent) {
        dropping = false;
        if (filesOver(event)) chosen = [...event.dataTransfer!.files];
    }

    /** Runs a library action; its error shows under the title. */
    async function act(work: () => Promise<unknown>) {
        failure = '';
        try { await work(); } catch (reason) { failure = reason instanceof Error ? reason.message : String(reason); }
    }

    const rename = (name: string) => act(() => library.saveRide({ ...record!, name }));

    function remove() {
        deleting = false;
        return act(async () => {
            await library.removeRide(key);
            router.replace(RECORDED);
        });
    }

    /** The exports of the whole ride, or of the selected part, whose files say so in their name. An export of the whole
     * ride is the stored file for its own format, else a file written from the samples. */
    function exportsOf(range: [number, number] | null) {
        const ride = record, read = source;
        const samplesOf = () => range ? slice(read!.samples, range) : read!.samples, name = () => range ? `${ride!.name} part` : ride!.name;
        const file = (format: RideRecord['format'], write: () => BlobPart) => () => {
            if (!ride || !read) return;
            const [type, extension] = format === 'fit' ? ['application/vnd.ant.fit', 'fit'] : ['application/gpx+xml', 'gpx'];
            download(ride.format === format && !range ? read.file : write(), type, name(), extension);
        };
        return [
            { label: 'Export FIT file', disabled: !read, run: file('fit', () => writeFitRide({ sport: fitSport(ride!.summary.bike), samples: samplesOf() }) as Uint8Array<ArrayBuffer>) },
            { label: 'Export GPX track', disabled: !read, run: file('gpx', () => writeGpx({ name: name(), points: ridePoints(samplesOf()), waypoints: [] })) },
            { label: 'Export table of the data (CSV)', note: 'One line for each point', disabled: !read,
                run: () => { if (ride && read) download(rideCsv(samplesOf()), 'text/csv', name(), 'csv'); } },
        ];
    }

    /** Share, then the exports of the whole ride; the share card is the whole ride. */
    const shareOrExport = $derived([{ label: 'Share', disabled: !record, run: () => { sharing = true; } }, ...exportsOf(null).map((item, i) => ({ ...item, rule: !i }))]);
    const partExports = $derived(exportsOf(part));

    const climbGrade = (climb: RideClimb) => formatPercent(climb.ascent / Math.max(1, (climb.to - climb.from) * 1000) * 100);
    const tenths = (km: number) => distanceIn(km * 1000).toFixed(1);
</script>

<svelte:window ondragover={event => { dropping = filesOver(event); }} ondrop={drop} ondragleave={event => { if (!event.relatedTarget) dropping = false; }} />
<input bind:this={picker} type="file" accept="image/*" multiple hidden
    onchange={event => { const files = [...event.currentTarget.files ?? []]; event.currentTarget.value = ''; if (files.length) chosen = files; }} />

<Detail message={record === undefined ? 'Loading…' : record === null ? 'This track is not in the library.' : undefined}
    name={record?.name ?? ''} nameLabel="Name" onrename={rename} more={[{ label: 'Delete', rule: true, danger: true, run: () => { deleting = true; } }]} {failure}>
    {#snippet tags()}<span class="obc-tag ride">{capital(noun)}</span>{/snippet}
    {#snippet meta()}
        {#if summary}
            {date} · {formatClock(summary.start)} to {formatClock(summary.start + summary.seconds)}
            {#if bike}· <Icon name={bike.icon} size={16} />{bike.label}{/if}
        {/if}
    {/snippet}
    {#snippet buttons()}
        <Menu label="Share or export" icon="share" iconOnPhone items={shareOrExport} />
        <button type="button" class="obc-key obc-amber" disabled={!samples} onclick={() => act(() => rideAgain(library, record!, samples))}><Icon name="repeat" />Go again</button>
    {/snippet}
    {#if summary}
        <div class="layout">
            <div class="main">
                <Figures label={`Whole ${noun}`} figures={[
                    { label: 'Distance', text: formatDistance(summary.lengthM) },
                    { label: 'Time moving', text: hours(summary.movingS) },
                    { label: 'Climb', text: formatHeight(summary.climbM), climb: true },
                    { label: 'Speed', text: speed === undefined ? '–' : formatSpeed(speed) },
                ]} />
                {#if source === null}<p class="note" role="alert">Its file cannot be read.</p>{/if}
                {#if samples && shares}
                    {#key key}<RideLines {samples} {shares} {speed} channels={numbers} {climbs} {limits} {photos} onphoto={id => opened = id} mark={share}
                        onpoint={next => share = next ?? undefined} {part} onpart={next => part = next} facts={partFacts} exports={partExports} {noun} />{/key}
                {/if}
                {#if climbs?.length}
                    <h2>Climbs</h2>
                    <ul class="climbs" class:powered={climbs.some(climb => climb.powerW !== undefined)}>
                        {#each climbs as climb (climb.first)}
                            <li>
                                <button type="button" aria-current={part?.[0] === climb.first && part[1] === climb.last || undefined} onclick={() => part = [climb.first, climb.last]}>
                                    <b>{#await townName(climb.top)}Climb{:then name}{name ? `To ${name}` : 'Climb'}{/await}</b>
                                    <span>{settings.units} {tenths(climb.from)} to {tenths(climb.to)}</span>
                                    <span><Icon name="triangle-up" size={9} />{formatHeight(climb.ascent)}</span>
                                    <span>{climbGrade(climb)}</span>
                                    <span>{hours(climb.seconds)}</span>
                                    {#if climb.powerW !== undefined}<span>{Math.round(climb.powerW)} W</span>{/if}
                                </button>
                            </li>
                        {/each}
                    </ul>
                {/if}
            </div>
            <aside>
                <div class="map">
                    <Picture {library} id={key} {summary} ride map photos={marks} onphoto={id => opened = id} mark={share} onpoint={next => share = next ?? undefined} part={lit} {lit} />
                </div>
                {#if zoneShown && zoneChannel}
                    {@const sensor = sensors[zoneShown]}
                    <div class="zones-head">
                        <h2>Time in each zone</h2>
                        {#if zoned.length > 1}
                            <Segmented compact label="Zones of" value={zoneShown} onChange={value => zoneSensor = value}
                                options={zoned.map(value => ({ value, label: sensors[value].label }))} />
                        {:else}
                            <span>{sensor.label}</span>
                        {/if}
                    </div>
                    <ZoneTimes channel={zoneChannel} unit={sensor.unit} missing={sensor.missing} />
                {/if}
                {#if samples}
                    <h2>Photos</h2>
                    <div class="photos">
                        {#each photos as photo, i (photo.id)}
                            <button type="button" aria-label={`Photo ${i + 1}`} onclick={() => opened = photo.id}><img src={photo.url} alt="" /></button>
                        {/each}
                        <button type="button" class="obc-key obc-tile" onclick={() => picker?.click()}><Icon name="plus" />Add photos</button>
                    </div>
                {/if}
            </aside>
        </div>
    {/if}
    {#if dropping}<p class="drop">Drop to add photos</p>{/if}
    {#if chosen && samples}<AddPhotos {library} ride={key} {noun} {samples} files={chosen} onClose={() => chosen = undefined} />{/if}
    {#if opened}<Photos {library} ride={key} card={record?.photo} photos={listed} first={opened} onClose={() => opened = undefined} />{/if}
    {#if sharing && record}<Share {library} id={key} name={record.name} summary={record.summary} {date} onClose={() => sharing = false} />{/if}
    {#if deleting}
        <Window title={`Delete this ${noun}?`} onClose={() => deleting = false}>
            <p>“{record?.name}” and its file leave the library. You cannot undo this.</p>
            <div class="window-buttons">
                <button type="button" class="obc-key obc-quiet" onclick={() => deleting = false}>Cancel</button>
                <button type="button" class="obc-key obc-danger" onclick={remove}>Delete</button>
            </div>
        </Window>
    {/if}
</Detail>

<style>
    .layout {
        display: grid;
        grid-template-columns: minmax(0, 1fr) 380px;
        gap: 32px;
        align-items: start;
    }
    .main, aside {
        display: flex;
        flex-direction: column;
        min-width: 0;
    }
    .main > :global(.lines) {
        margin-top: 20px;
    }
    .obc-tag.ride {
        border-color: var(--ride);
        color: color-mix(in srgb, var(--ride) 80%, var(--ink));
    }
    h2 {
        margin: 26px 0 8px;
        font: 700 17px/1.3 var(--sans);
    }
    .note {
        margin: 14px 0 0;
        color: var(--ink-soft);
    }
    ul {
        margin: 0;
        padding: 0;
        list-style: none;
    }
    .climbs li {
        border-top: 1px solid var(--line);
    }
    .climbs button {
        display: grid;
        grid-template-columns: minmax(0, 1fr) 170px 90px 70px 70px;
        gap: 12px;
        align-items: center;
        width: 100%;
        height: 40px;
        padding: 0 6px;
        border: 0;
        border-radius: var(--radius-control);
        background: none;
        color: var(--ink);
        font-size: 14px;
        text-align: left;
        white-space: nowrap;
        transition: background-color var(--tint) var(--arrive);
    }
    .powered button {
        grid-template-columns: minmax(0, 1fr) 170px 90px 70px 70px 70px;
    }
    .climbs button:hover, .climbs [aria-current="true"] {
        background: var(--tan-1);
    }
    .climbs b {
        overflow: hidden;
        text-overflow: ellipsis;
    }
    .climbs span {
        display: flex;
        align-items: center;
        justify-content: flex-end;
        gap: 4px;
        font: 700 14px var(--mono);
        font-variant-numeric: tabular-nums;
    }
    .map {
        display: grid;
        height: 300px;
    }
    .zones-head {
        display: flex;
        align-items: center;
        gap: 12px;
        margin: 22px 0 8px;
    }
    .zones-head h2 {
        margin: 0;
    }
    .zones-head > :last-child:not(h2) {
        margin-left: auto;
    }
    .zones-head > span {
        color: var(--ink-soft);
        font-size: 14px;
    }
    .photos {
        display: grid;
        grid-template-columns: repeat(3, minmax(0, 1fr));
        gap: 8px;
    }
    .photos > button:not(.obc-key) {
        height: 84px;
        padding: 0;
        overflow: hidden;
        border: 0;
        border-radius: 4px;
        background: var(--tan-1);
    }
    .photos img {
        display: block;
        width: 100%;
        height: 100%;
        object-fit: cover;
    }
    .photos .obc-tile {
        height: 84px;
        min-width: 0;
    }
    /* The plate of the pointer, at the foot of the window, while files are over the page. */
    .drop {
        position: fixed;
        bottom: 24px;
        left: 50%;
        z-index: 5;
        margin: 0;
        padding: 6px 12px;
        border-radius: var(--radius-control);
        background: var(--ink);
        color: var(--panel);
        font: 600 13px/1.4 var(--sans);
        translate: -50%;
        pointer-events: none;
    }
    /* One column: the map first, as the picture of the page, then the figures, the lines and the rest. */
    @media (max-width: 1000px) {
        .layout {
            display: flex;
            flex-direction: column;
            align-items: stretch;
            gap: 0;
        }
        .main, aside {
            display: contents;
        }
        .map {
            order: -1;
            height: auto;
            margin-bottom: 20px;
            aspect-ratio: 3 / 2;
        }
        .climbs button, .powered button {
            grid-template-columns: minmax(0, 1fr) repeat(4, max-content);
        }
        .powered button {
            grid-template-columns: minmax(0, 1fr) repeat(5, max-content);
        }
    }
    @media (max-width: 760px) {
        /* The name of a climb and its stretch on one line, its numbers on the next, ending at the right edge. */
        .climbs button, .powered button {
            grid-template-columns: repeat(4, minmax(0, 1fr));
            row-gap: 2px;
            height: auto;
            padding: 8px 4px;
        }
        .climbs b {
            grid-column: 1 / 3;
        }
        .climbs span:nth-of-type(1) {
            grid-column: 3 / 5;
        }
        .climbs:not(.powered) span:nth-of-type(2) {
            grid-column-start: 2;
        }
    }
</style>
