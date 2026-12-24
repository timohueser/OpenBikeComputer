<script lang="ts">
    import { onMount } from 'svelte';
    import Segmented from '../lib/ui/Segmented.svelte';
    import Icon from '../lib/ui/Icon.svelte';
    import Window from '../lib/ui/Window.svelte';
    import { saveBlob } from '../lib/download';
    import { router } from '../lib/router.svelte';
    import { loadBackup, saveBackup } from '../lib/library/backup';
    import type { Library } from '../lib/library/store';
    import { TooLarge } from '../lib/library/zip';
    import RiderValue from './RiderValue.svelte';
    import { RANGES, readSettings, settings, updateSettings, type Photos, type Units } from '../lib/settings/settings.svelte';
    import { heartRateZones, powerZones } from '../lib/settings/zones';
    import { indoor } from '../lib/trailview/ride/indoor';
    import { appearance, setLook, type Look } from '../lib/theme.svelte';

    let { library }: { library: Library } = $props();

    const units: { value: Units; label: string }[] = [{ value: 'km', label: 'Kilometres' }, { value: 'mi', label: 'Miles' }];
    const photos: { value: Photos; label: string }[] = [{ value: 'ask', label: 'Ask first' }, { value: 'always', label: 'Always show' }];
    const looks: { value: Look; label: string }[] = [{ value: 'system', label: 'As the computer' }, { value: 'light', label: 'Light' }, { value: 'dark', label: 'Dark' }];
    const values = [
        { key: 'maxHr', label: 'Maximum heart rate', unit: 'bpm', zones: heartRateZones },
        { key: 'ftp', label: 'Threshold power (FTP)', unit: 'W', zones: powerZones },
    ] as const;

    let counts = $state<{ routes: number; rides: number } | null>(null);
    let message = $state('');
    let busy = $state(false);
    let confirming = $state(false);
    let failure = $state('');
    let file: HTMLInputElement;
    const heading = $props.id();

    const plural = (count: number, word: string) => `${count} ${word}${count === 1 ? '' : 's'}`;
    const text = (error: unknown) => error instanceof Error ? error.message : String(error);

    async function count() {
        const [routes, rides] = await Promise.all([library.routes(), library.rides()]);
        counts = { routes: routes.length, rides: rides.length };
    }
    onMount(() => { count().catch(error => message = text(error)); });

    const setValue = (key: 'maxHr' | 'ftp', value: number | null) =>
        updateSettings({ [key]: value === null ? null : { value, at: Math.floor(Date.now() / 1000), device: false } });

    async function run(work: () => Promise<string | void>) {
        busy = true;
        message = '';
        try {
            message = await work() ?? '';
            await count();
        } catch (error) {
            message = text(error);
        } finally {
            busy = false;
        }
    }

    /** With its photos, the library is too large for one backup file: the button saves a backup with no photos. */
    let noPhotos = $state(false);

    const save = () => run(async () => {
        try {
            saveBlob(await saveBackup(library, $state.snapshot(settings), !noPhotos), `openbikecomputer-${new Date().toLocaleDateString('en-CA')}.zip`);
        } catch (error) {
            if (noPhotos || !(error instanceof TooLarge) || !(await library.photoIds()).length) throw error;
            noPhotos = true;
            return 'With its photos, the library is too large for one backup file. A backup with no photos holds the routes and the tracks.';
        }
    });

    function load(chosen: File | undefined) {
        file.value = '';
        if (!chosen) return;
        void run(async () => {
            const added = await loadBackup(library, chosen);
            if (added.settings) updateSettings(readSettings(added.settings));
            return added.photos ? `Added ${plural(added.routes, 'route')}, ${plural(added.rides, 'track')} and ${plural(added.photos, 'photo')}.`
                : `Added ${plural(added.routes, 'route')} and ${plural(added.rides, 'track')}.`;
        });
    }

    async function deleteAll() {
        busy = true;
        failure = '';
        try {
            await Promise.all([library.clear(), indoor.clear()]);
            location.reload();
        } catch (error) {
            failure = text(error);
            busy = false;
        }
    }
</script>

<Window title="Settings" large onClose={() => router.closeSettings()}>
    <div class="row">
        <strong>Units</strong>
        <Segmented label="Units" options={units} value={settings.units} onChange={value => updateSettings({ units: value })} compact />
    </div>
    <div class="row">
        <strong>Look</strong>
        <Segmented label="Look" options={looks} value={appearance.look} onChange={setLook} compact />
    </div>
    <div class="row">
        <strong>Place photos</strong>
        <Segmented label="Place photos" options={photos} value={settings.photos} onChange={value => updateSettings({ photos: value })} compact />
    </div>
    {#each values as { key, label, unit, zones } (key)}
        <RiderValue id={key} {label} {unit} value={settings[key]} range={RANGES[key]} {zones} onSet={value => setValue(key, value)} />
    {/each}
    <p class="note">A new track from the OpenBikeComputer brings the values of the device, and they replace these. A track keeps its values when you change them later.</p>
    <section aria-labelledby={heading}>
        <h3 id={heading}>Your library</h3>
        <p class="count">
            {#if counts}{plural(counts.routes, 'route')} and {plural(counts.rides, 'track')} are saved in this browser only.{/if}
        </p>
        <div class="buttons">
            <button type="button" class="obc-key obc-small" onclick={save} disabled={busy || !counts || counts.routes + counts.rides === 0}>{noPhotos ? 'Save a backup with no photos' : 'Save a backup file'}</button>
            <button type="button" class="obc-key obc-small" onclick={() => file.click()} disabled={busy}>Load a backup file</button>
            <input bind:this={file} type="file" accept=".zip,application/zip" hidden onchange={event => load(event.currentTarget.files?.[0])} />
            <button type="button" class="obc-key obc-small obc-quiet obc-danger" onclick={() => confirming = true} disabled={busy}><Icon name="trash" size={16} />Delete all</button>
        </div>
        <p class="message" role="status">{message}</p>
    </section>
</Window>

{#if confirming}
    <Window title="Delete all?" onClose={() => { confirming = false; failure = ''; }}>
        {#snippet children(close)}
        <p>Your routes, tracks and indoor rides leave this browser. The device keeps its own, and its tracks come in again at the next connection. Close other tabs of this app first.</p>
        {#if failure}<p class="message" role="alert">{failure}</p>{/if}
        <div class="window-buttons">
            <button type="button" class="obc-key obc-quiet" onclick={close}>Cancel</button>
            <button type="button" class="obc-key obc-danger" onclick={deleteAll} disabled={busy}>Delete all</button>
        </div>
        {/snippet}
    </Window>
{/if}

<style>
    /* A row is a name and its value; a line stands between two rows. */
    .row, section {
        padding: 13px 0;
        border-top: 1px solid var(--line);
    }
    .row {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: 6px 16px;
    }
    /* The header of the window draws the first line. */
    .row:first-child {
        padding-top: 0;
        border-top: 0;
    }
    .note, .count, .message {
        margin: 0;
        color: var(--ink-soft);
        font-size: 13px;
        text-wrap: pretty;
    }
    /* The note belongs to the two values above it. */
    .note {
        margin-top: -7px;
        padding-bottom: 13px;
    }
    h3 {
        margin: 0;
        font: 700 15px/1.45 var(--sans);
    }
    .buttons {
        display: flex;
        flex-wrap: wrap;
        gap: 8px;
        margin-top: 6px;
    }
    /* Beside the backup keys the delete is quiet, at the far end; its window asks before it deletes. */
    .buttons .obc-danger {
        margin-left: auto;
    }
    .message {
        margin-top: 10px;
    }
    .message:empty {
        margin: 0;
    }
    @media (max-width: 760px) {
        .row { flex-wrap: wrap; }
    }
</style>
