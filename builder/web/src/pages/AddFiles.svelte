<!-- The window "Add files": it reads GPX and FIT files, photos, folders and ZIP exports, counts the rides, the planned
     routes and the photos in them, and adds them to the library. A photo goes to the ride of its time, a stored ride or
     one of the files. A file that cannot be read has a line of its own; the others still come in. After adding, the
     window closes, and the new routes and rides are on top of the list of the Routes page. -->
<script lang="ts">
    import { onDestroy } from 'svelte';
    import { SvelteMap } from 'svelte/reactivity';
    import { readFit, type FitSample } from '../lib/core/fit';
    import { readGpx } from '../lib/core/gpx';
    import { readFiles, reasons, type Found, type Item, type Readers } from '../lib/library/import';
    import { photoFacts, type PhotoFacts } from '../lib/library/photo-time';
    import { addPhoto, isHeic, smallPicture } from '../lib/library/photos';
    import type { RideRecord } from '../lib/library/records';
    import type { Library } from '../lib/library/store';
    import { planFromFile } from '../lib/planner/gpx-import';
    import { canHoldPhoto, photoRide, type PhotoPlace, type PhotoRide } from '../lib/ride/photos';
    import { rideSamples } from '../lib/ride/samples';
    import { formatDistance } from '../lib/settings/format';
    import Icon from '../lib/ui/Icon.svelte';
    import Segmented from '../lib/ui/Segmented.svelte';
    import Window from '../lib/ui/Window.svelte';
    import { fresh } from './routes/fresh.svelte';
    import { dayText } from './routes/rows';

    let { library, onClose }: { library: Library; onClose: () => void } = $props();

    type PhotoFile = Extract<Found, { kind: 'photo' }>;
    type RideCandidate = PhotoRide & { record: RideRecord };
    type PhotoMatch = { ride: RideCandidate; at: PhotoPlace };
    type PhotoSearch = { facts: PhotoFacts; rides: RideCandidate[]; match?: PhotoMatch };
    const readers: Readers = { gpx: readGpx, fit: readFit };
    /** The kinds of the bar and of the counts. A file that cannot be read has a line of its own. */
    const KINDS = [
        { kind: 'ride', one: 'track', label: 'tracks' },
        { kind: 'route', one: 'planned route', label: 'planned routes' },
        { kind: 'photo', one: 'photo', label: 'photos' },
        { kind: 'known', one: 'is in your library already', label: 'are in your library already' },
    ] as const;
    /** The rows show this many files until the rider asks for all; the counts then tell the others. */
    const FIRST = 4;

    // `found` is not reactive: a large export has thousands of records. `listed` follows `version`.
    const found: Found[] = [];
    const plannedRides = new Set<RideRecord>();
    const photoSearches = new SvelteMap<PhotoFile, PhotoSearch>();
    /** The files that are added, so that "Add" after an error goes on with the others. */
    const done = new Set<Found>();
    let version = $state(0);
    let fileCounts = $state({ ride: 0, route: 0, known: 0, unreadable: 0 });
    const counts = $derived({ ...fileCounts, photo: [...photoSearches.values()].filter(search => search.match).length });
    /** The names of the photos that fit no ride. */
    let unplaced = $state<string[]>([]);
    let source = $state('');
    let phase = $state<'empty' | 'reading' | 'matching' | 'read' | 'adding'>('empty');
    let added = $state({ ride: 0, route: 0, photo: 0 });
    let message = $state('');
    let expanded = $state(false);
    /** A file that can be a ride or a planned route is in the list. */
    let choice = $state(false);
    let over = $state(false);
    let input: HTMLInputElement;
    let controller = new AbortController();

    const total = $derived((void version, found.length + unplaced.length));
    const toAdd = $derived(counts.ride + counts.route + counts.photo - added.ride - added.route - added.photo);
    /** The files of the rows, with their places in `found`. */
    const listed = $derived((void version, found.flatMap((file, i) => file.kind === 'unreadable' ? [] : [{ file, i }])));
    const shown = $derived(expanded ? listed : listed.slice(0, FIRST));
    const hidden = $derived(listed.length - shown.length);
    /** The files that cannot be read, by reason. */
    const unreadable = $derived((void version, found.reduce((by, file) => file.kind === 'unreadable'
        ? by.set(file.reason, [...by.get(file.reason) ?? [], file.name]) : by, new Map<string, string[]>())));

    onDestroy(() => controller.abort());

    async function read(items: Item[]): Promise<void> {
        if (!items.length || phase === 'adding') return;
        controller.abort();
        const current = controller = new AbortController();
        found.length = 0;
        plannedRides.clear();
        photoSearches.clear();
        done.clear();
        fileCounts = { ride: 0, route: 0, known: 0, unreadable: 0 };
        added = { ride: 0, route: 0, photo: 0 };
        unplaced = [];
        source = items.length === 1 ? items[0].name : '';
        message = '';
        expanded = choice = false;
        phase = 'reading';
        version++;
        // The rides that a photo can be of, made at the first photo of this read.
        let rides: ReturnType<typeof photoRides> | undefined;
        try {
            for await (const read of readFiles(items, library, readers, current.signal)) {
                const file = read.kind === 'photo' ? await place(read, () => rides ??= photoRides(), current.signal) : read;
                // A file of a run that a new drop or Cancel stopped.
                if (current.signal.aborted) return;
                if (!file) { unplaced.push(read.name); continue; }
                found.push(file);
                if (file.kind !== 'photo') fileCounts[file.kind]++;
                if (file.kind === 'route' && file.other?.kind === 'ride') plannedRides.add(file.other.ride);
                if ('other' in file && file.other) choice = true;
                version++;
            }
        } catch (error) {
            if (current.signal.aborted) return;
            message = error instanceof Error ? error.message : String(error);
        }
        phase = 'read';
    }

    /** Keep the ride form available so a change of choice never rereads a photo. */
    async function photoRides(): Promise<RideCandidate[]> {
        const ride = (record: RideRecord, file: () => Promise<Blob | undefined>): RideCandidate => {
            let samples: Promise<FitSample[] | undefined> | undefined;
            return { record, summary: record.summary,
                samples: () => samples ??= file().then(blob => blob && rideSamples(record, blob)).catch(() => undefined) };
        };
        return [...(await library.rides()).map(record => ride(record, () => library.rideFile(record.key))),
            ...found.flatMap(file => {
                const candidate = file.kind === 'route' ? file.other : file;
                return candidate?.kind === 'ride' ? [ride(candidate.ride, candidate.open)] : [];
            })].sort((a, b) => a.summary.start - b.summary.start);
    }

    /** A photo with its ride, a file that the browser cannot open, or undefined for a photo that fits no ride. */
    async function place(file: PhotoFile, rides: () => ReturnType<typeof photoRides>, signal: AbortSignal): Promise<Found | undefined> {
        const unreadable = (reason: string): Found => ({ file: file.file, name: file.name, kind: 'unreadable', reason });
        const blob = await file.open().catch(() => undefined);
        if (signal.aborted) return undefined;
        if (!blob) return unreadable(reasons.damaged);
        const search = await rematch({ rides: await rides(), facts: await photoFacts(blob) }, signal);
        if (!search.match && !search.rides.some(ride => plannedRides.has(ride.record) && canHoldPhoto(ride.summary, search.facts))) return undefined;
        // A later switch can make a planned ride eligible, so validate its photos too.
        if (!await smallPicture(blob).then(() => true, () => false)) return unreadable(isHeic({ name: file.name, type: blob.type }) ? reasons.heic : reasons.damaged);
        if (signal.aborted) return undefined;
        photoSearches.set(file, search);
        return file;
    }

    async function rematch(search: PhotoSearch, signal: AbortSignal): Promise<PhotoSearch> {
        const match = await photoRide(search.rides, search.facts, { signal, eligible: ride => !plannedRides.has(ride.record) });
        return { ...search, match };
    }

    function drop(event: DragEvent): void {
        event.preventDefault();
        over = false;
        // The items of a drop can be read only during the event.
        const items = [...event.dataTransfer?.items ?? []].flatMap((item): Item[] => {
            if (item.kind !== 'file') return [];
            const entry = item.webkitGetAsEntry(), file = entry ? null : item.getAsFile();
            return entry ? [entry] : file ? [file] : [];
        });
        void read(items);
    }

    /** Writes one by one. A false from the library means another tab or an earlier file added the same record. When all
     * are written, the new routes and rides get their mark and the window closes. */
    async function add(close: () => void): Promise<void> {
        phase = 'adding';
        message = '';
        const { signal } = controller;
        for (let i = 0; i < found.length && !signal.aborted; i++) {
            const file = found[i];
            if (file.kind !== 'ride' && file.kind !== 'route' && file.kind !== 'photo' || done.has(file)) continue;
            let ok: boolean;
            try {
                if (file.kind === 'photo') {
                    const match = photoSearches.get(file)?.match;
                    if (!match) continue;
                    ok = await addPhoto(library, match.ride.record.key, await file.open(), match.at);
                } else {
                    ok = file.kind === 'ride' ? await library.addRide(file.ride, await file.open())
                        : await library.addRoute(await planFromFile(await file.open(), file.id, file.bike));
                }
            } catch (error) {
                message = error instanceof Error ? error.message : String(error);
                phase = 'read';
                return;
            }
            done.add(file);
            if (ok) {
                added[file.kind]++;
                if (file.kind !== 'photo') fresh.add(file.kind === 'ride' ? file.ride.key : file.id);
            } else {
                if (file.kind === 'photo') photoSearches.delete(file);
                else fileCounts[file.kind]--;
                fileCounts.known++;
                found[i] = { file: file.file, name: file.name, kind: 'known' };
                version++;
            }
        }
        if (!signal.aborted) close();
    }

    const FORMS = [{ value: 'ride', label: 'Track' }, { value: 'route', label: 'Planned route' }] as const;

    /** A GPX file with times becomes a ride or a planned route, as the rider chooses. */
    async function swap(i: number): Promise<void> {
        const file = found[i];
        if (file.kind !== 'ride' && file.kind !== 'route' || !file.other) return;
        const ride = file.kind === 'ride' ? file : file.other;
        if (ride.kind !== 'ride') return;
        fileCounts[file.kind]--;
        fileCounts[file.other.kind as 'ride' | 'route']++;
        found[i] = file.other;
        if (file.kind === 'ride') plannedRides.add(ride.ride);
        else plannedRides.delete(ride.ride);
        version++;

        controller.abort();
        const { signal } = controller = new AbortController();
        phase = 'matching';
        for (const [photo, search] of photoSearches) {
            const updated = await rematch(search, signal);
            if (signal.aborted) return;
            photoSearches.set(photo, updated);
        }
        phase = 'read';
    }

    const plural = (n: number, one: string, many: string) => `${n.toLocaleString('en')} ${n === 1 ? one : many}`;
    const and = (parts: string[]) => parts.length > 1 ? `${parts.slice(0, -1).join(', ')} and ${parts.at(-1)}` : parts[0];
    /** "a, b and c", or "a, b and 3 more" for more than three. */
    const names = (all: string[]) => and(all.length > 3 ? [...all.slice(0, 2), `${all.length - 2} more`] : all);

    /** The length of a ride or a planned route, and the day of a ride. */
    const factsOf = (file: Found & { kind: 'ride' | 'route' }) => file.kind === 'ride'
        ? `${formatDistance(file.ride.summary.lengthM)} · ${dayText(file.ride.summary.start * 1000)}` : formatDistance(file.lengthM);
    /** A file with times can be a ride or a planned route; the other form of a file with none cannot be chosen. No form can be
     * while the files are read or added, nor once the file is written. */
    const forms = (file: Found & { kind: 'ride' | 'route' }) => {
        const fixed = phase === 'reading' || phase === 'adding' || done.has(file);
        return FORMS.map(form => ({ ...form, disabled: fixed || form.value !== file.kind && !file.other }));
    };
</script>

<Window title="Add files" {onClose}>
    {#snippet children(close)}
        <div
            class="drop"
            class:empty={phase === 'empty'}
            class:over
            role="region"
            aria-label="Drop files or a folder"
            ondragover={event => { event.preventDefault(); over = true; }}
            ondragleave={() => over = false}
            ondrop={drop}
        >
            <Icon name="upload" size={20} />
            <span class="what">
                Drop files or a folder here
                {#if phase === 'empty'}<small>GPX and FIT files, photos you took on the way, or the ZIP file with all your data from Strava, Komoot or Garmin.</small>{/if}
            </span>
            <button type="button" class="obc-key obc-small" onclick={() => input.click()} disabled={phase === 'adding'}>Choose files</button>
            <input bind:this={input} type="file" multiple hidden aria-label="Choose files"
                onchange={() => { void read([...input.files ?? []]); input.value = ''; }} />
        </div>

        {#if phase !== 'empty'}
            <section aria-label="Files read">
                <div class="read">
                    <p><strong>{plural(total, 'file', 'files')} read</strong>{#if source}<span>from {source}</span>{/if}{#if phase === 'reading'}<span>reading…</span>{:else if phase === 'matching'}<span>matching photos…</span>{/if}</p>
                    <div class="bar" aria-hidden="true">
                        {#each KINDS as { kind } (kind)}{#if counts[kind]}<span class={kind} style:flex-grow={counts[kind]}></span>{/if}{/each}
                    </div>
                </div>
                {#if listed.length > FIRST}
                    <dl class="counts">
                        {#each KINDS as { kind, one, label } (kind)}
                            <div class={kind} class:none={counts[kind] === 0}><dt>{counts[kind] === 1 ? one : label}</dt><dd>{counts[kind].toLocaleString('en')}</dd></div>
                        {/each}
                    </dl>
                {/if}
                {#if shown.length}
                    <ul class:expanded>
                        <!-- By place, so that the keys of a file keep the focus when its form changes. -->
                        {#each shown as { file, i }, n (n)}
                            <li class={file.kind}>
                                <i aria-hidden="true"></i>
                                {#if file.kind === 'ride' || file.kind === 'route'}
                                    <span class="file"><b title={file.file}>{file.name}</b><span class="facts">{factsOf(file)}</span></span>
                                    <Segmented compact label={`${file.name}: track or planned route`} options={forms(file)} value={file.kind}
                                        onChange={kind => { if (kind !== file.kind) void swap(i); }} />
                                {:else if file.kind === 'photo'}
                                    {@const match = photoSearches.get(file)?.match}
                                    <span class="file"><b title={file.file}>{file.name}</b><span class="facts">{match ? `photo of ${match.ride.record.name}` : phase === 'matching' ? 'matching…' : 'fits no track'}</span></span>
                                {:else}
                                    <span class="file"><b title={file.file}>{file.name}</b></span>
                                    <span class="obc-tag">in your library already</span>
                                {/if}
                            </li>
                        {/each}
                    </ul>
                    {#if hidden > 0}
                        <button type="button" class="more" onclick={() => expanded = true}>and {hidden.toLocaleString('en')} more ›</button>
                    {/if}
                {/if}
                {#each unreadable as [reason, files] (reason)}
                    <p class="obc-line obc-warn"><Icon name="warning" size={18} /><span><b>{names(files)}</b>
                        {files.length === 1 ? 'is' : 'are'} not readable: {reason}. {files.length === 1 ? 'It is' : 'They are'} not added.</span></p>
                {/each}
                {#if choice}<p class="hint">A file with times comes in as a track. You can change it to a planned route.</p>{/if}
                {#if unplaced.length}<p class="hint">{names(unplaced)} {unplaced.length === 1 ? 'fits no track. It is' : 'fit no track. They are'} not added.</p>{/if}
            </section>
        {/if}

        {#if message}<p class="obc-line obc-warn message" role="alert"><Icon name="warning" size={18} />{message}</p>{/if}

        <div class="window-buttons">
            <button type="button" class="obc-key" onclick={() => { controller.abort(); close(); }}>Cancel</button>
            <button type="button" class="obc-key obc-amber" onclick={() => add(close)} disabled={phase !== 'read' || toAdd === 0}>
                {phase === 'adding' ? `Adding… ${toAdd.toLocaleString('en')} left` : phase === 'empty' ? 'Add to the library' : `Add ${toAdd.toLocaleString('en')} to the library`}
            </button>
        </div>
    {/snippet}
</Window>

<style>
    /* With files in the list the place to drop is one low row, so the list and the key that adds lead. */
    .drop {
        display: flex;
        align-items: center;
        gap: 10px;
        min-height: 64px;
        padding: 0 14px;
        border: 1.5px dashed var(--line-strong);
        border-radius: var(--radius-frame);
        color: var(--ink-soft);
        transition: background-color var(--tint) var(--arrive), border-color var(--tint) var(--arrive);
    }
    .drop.empty {
        padding-block: 14px;
    }
    .drop.over {
        border-color: var(--ink);
        background: var(--tan-1);
    }
    .drop :global(svg) {
        flex: none;
    }
    .what {
        display: flex;
        flex-direction: column;
        gap: 2px;
        min-width: 0;
    }
    small {
        font-size: 13px;
    }
    .drop .obc-key {
        flex: none;
        margin-left: auto;
    }
    section {
        margin-top: 16px;
    }
    .read {
        display: flex;
        align-items: center;
        gap: 12px;
    }
    .read p {
        display: flex;
        flex-wrap: wrap;
        align-items: baseline;
        gap: 2px 8px;
        max-width: 60%;
        margin: 0;
    }
    .read span {
        color: var(--ink-soft);
        font-size: 13px;
    }
    .bar {
        display: flex;
        flex: 1;
        gap: 2px;
        min-width: 60px;
        height: 8px;
        overflow: hidden;
        border-radius: 2px;
    }
    .bar span {
        flex-basis: 0;
        background: var(--kind);
    }
    .ride { --kind: var(--ride); }
    .route { --kind: var(--route); }
    .photo { --kind: var(--amber); }
    .known { --kind: var(--line); }
    /* One line under the bar: the colour, the number, the kind. A term comes before its value in the markup. */
    .counts {
        display: flex;
        flex-wrap: wrap;
        gap: 2px 18px;
        margin: 10px 0 0;
        font-size: 13px;
    }
    .counts div {
        display: flex;
        flex-direction: row-reverse;
        align-items: center;
        gap: 5px;
    }
    .counts .none {
        display: none;
    }
    .counts div::after {
        width: 9px;
        height: 9px;
        margin-right: 1px;
        border-radius: 2px;
        background: var(--kind);
        content: "";
    }
    dd {
        margin: 0;
        font: 700 13px var(--mono);
        font-variant-numeric: tabular-nums;
    }
    dt {
        color: var(--ink-soft);
    }
    ul {
        margin: 10px 0 0;
        padding: 0;
        border-bottom: 1px solid var(--line);
        list-style: none;
    }
    ul.expanded {
        max-height: 40dvh;
        overflow: auto;
    }
    li {
        display: grid;
        grid-template-columns: 10px minmax(0, 1fr) auto;
        align-items: center;
        gap: 10px;
        min-height: 54px;
        padding: 6px 0;
        border-top: 1px solid var(--line);
    }
    i {
        width: 10px;
        height: 10px;
        border-radius: 2px;
        background: var(--kind);
    }
    .file {
        display: flex;
        flex-direction: column;
        gap: 2px;
        min-width: 0;
    }
    .file b {
        overflow: hidden;
        font-size: 15px;
        text-overflow: ellipsis;
        white-space: nowrap;
    }
    .known b {
        color: var(--ink-soft);
        font-weight: 600;
    }
    .facts {
        color: var(--ink-soft);
        font: 12px/1.4 var(--mono);
        font-variant-numeric: tabular-nums;
    }
    .more {
        padding: 8px 0 0;
        border: 0;
        background: none;
        color: var(--ink-soft);
        font-size: 13px;
    }
    .more:hover {
        color: var(--ink);
    }
    .obc-line {
        margin: 10px 0 0;
    }
    .hint {
        margin: 8px 0 0;
        color: var(--ink-soft);
        font-size: 13px;
    }
    .message {
        margin-top: 12px;
    }
    /* A row with the choice has its keys under the name. */
    @media (max-width: 520px) {
        .drop.empty {
            display: grid;
            grid-template-columns: auto 1fr;
            align-items: start;
        }
        .drop.empty .obc-key {
            grid-column: 2;
            justify-self: start;
            margin-left: 0;
        }
        li:has(:global([role="radiogroup"])) {
            grid-template-columns: 10px minmax(0, 1fr);
        }
        li :global([role="radiogroup"]) {
            grid-column: 2;
            justify-self: start;
        }
    }
</style>
