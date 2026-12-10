<script lang="ts">
    import { onMount, tick } from 'svelte';
    import { planTitle } from '../../lib/planner/editor';
    import type { RouteSummary } from '../../lib/library/records';
    import type { Plan } from '../../lib/planner/library';
    import Icon from '../../lib/ui/Icon.svelte';
    import { drop } from '../../lib/ui/motion';
    import { distanceIn, heightIn, heightUnit } from '../../lib/settings/format';
    import { settings } from '../../lib/settings/settings.svelte';

    let { plans, unreadable, onDeleteUnreadable, activeId, busy, error, gpxNames, onClose, onOpen, onRename, onDuplicate, onDelete, onDownload, onImport, onGpx }: {
        plans: Plan[];
        /** Saved records that are not valid plans and are not listed. */
        unreadable: number;
        onDeleteUnreadable: () => void;
        activeId: string; busy: boolean; error: string;
        /** The GPX files that wait for a choice, in day order. */
        gpxNames: string[] | null;
        onClose: () => void; onOpen: (plan: Plan) => void; onRename: (plan: Plan, name: string) => Promise<unknown>;
        onDuplicate: (plan: Plan) => void; onDelete: (plan: Plan) => void; onDownload: (plan: Plan) => void;
        onImport: (files: File[]) => void;
        /** `true` plans the files on roads, `false` keeps their lines, `null` cancels. */
        onGpx: (roads: boolean | null) => void;
    } = $props();

    const figures = ({ days, lengthM, climbM }: RouteSummary) =>
        [...days > 1 ? [`${days} days`] : [], `${distanceIn(lengthM).toFixed(1)} ${settings.units}`, `↑ ${Math.round(heightIn(climbM))} ${heightUnit()}`].join(' · ');

    let renaming = $state<string | null>(null);
    let name = $state('');
    let panel: HTMLElement;
    let picker: HTMLInputElement;
    let closer: HTMLButtonElement;
    let keep = $state<HTMLButtonElement>();

    $effect(() => { if (gpxNames) keep?.focus(); });

    onMount(() => {
        const opener = document.activeElement as HTMLElement | null;
        closer.focus();
        return () => opener?.focus();
    });

    function key(event: KeyboardEvent) {
        if (event.key === 'Escape') {
            event.stopPropagation();
            if (gpxNames) onGpx(null);
            else if (renaming) renaming = null;
            else onClose();
        }
    }

    async function rename(plan: Plan) {
        if (!name.trim()) return;
        await onRename(plan, name.trim());
        if (!error) renaming = null;
    }
</script>

<svelte:window onpointerdown={event => { if (!panel.contains(event.target as Node)) onClose(); }} />

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section class="library obc-float" aria-label="My routes" bind:this={panel} onkeydown={key} in:drop>
    <header>
        <h2>My routes</h2>
        <button type="button" class="close" aria-label="Close My routes" bind:this={closer} onclick={onClose}><Icon name="close" /></button>
    </header>
    <p class="storage">Saved in this browser. Download a plan file to keep a backup or move it to another device.</p>
    <input class="file" type="file" multiple accept=".obcplan,.gpx,application/json,application/gpx+xml" aria-label="Import plan or GPX files" bind:this={picker} onchange={() => {
        const files = [...picker.files ?? []];
        if (files.length) onImport(files);
        picker.value = '';
    }} />
    <button type="button" class="import obc-key obc-small" disabled={busy} onclick={() => picker.click()}>Import plan or GPX files</button>
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    {#if unreadable}
        <p class="error">{unreadable === 1 ? '1 saved route cannot be read. It is not in the list.' : `${unreadable} saved routes cannot be read. They are not in the list.`}
            <button type="button" class="obc-key obc-small obc-quiet" disabled={busy} onclick={onDeleteUnreadable}>Delete {unreadable === 1 ? 'it' : 'them'}</button></p>
    {/if}
    {#if gpxNames}
        <section class="gpx obc-frame" aria-label="Import GPX">
            {#if gpxNames.length > 1}
                <h3>New trip · {gpxNames.length} days</h3>
                <ol>{#each gpxNames as name, i (i)}<li>{name}</li>{/each}</ol>
            {:else}
                <h3>{gpxNames[0]}</h3>
            {/if}
            <button type="button" class="obc-key obc-small" disabled={busy} bind:this={keep} onclick={() => onGpx(false)}>Keep the file's line</button>
            <button type="button" class="obc-key obc-small" disabled={busy} onclick={() => onGpx(true)}>Plan it on roads</button>
            <button type="button" class="obc-key obc-small obc-quiet" disabled={busy} onclick={() => onGpx(null)}>Cancel</button>
        </section>
    {/if}
    {#if !plans.length}
        <p class="empty">Your routes appear here when you choose a point on the map.</p>
    {:else}
        <ul>
            {#each plans as plan (plan.id)}
                <li>
                    {#if renaming === plan.id}
                        <form onsubmit={event => { event.preventDefault(); void rename(plan); }}>
                            <label>Route name<input class="obc-field" aria-label="Route name" maxlength="120" bind:value={name} disabled={busy} /></label>
                            <button type="submit" class="obc-key obc-small" disabled={busy || !name.trim()}>Rename</button>
                            <button type="button" class="obc-key obc-small obc-quiet" onclick={() => renaming = null}>Cancel</button>
                        </form>
                    {:else}
                        <button type="button" class="open" disabled={busy} aria-current={plan.id === activeId ? 'true' : undefined} onclick={() => onOpen(plan)}>
                            <strong>{plan.name || planTitle(plan.trip)}</strong>
                            <span>{plan.summary ? figures(plan.summary) : 'No route yet'}</span>
                            <small>{plan.id === activeId ? 'Open · ' : ''}Edited {new Date(plan.updatedAt).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' })}</small>
                        </button>
                        <div class="actions">
                            <button type="button" class="obc-key obc-small obc-quiet" disabled={busy} onclick={() => { renaming = plan.id; name = plan.name || planTitle(plan.trip); void tick().then(() => panel.querySelector<HTMLInputElement>('[aria-label="Route name"]')?.select()); }}>Rename</button>
                            <button type="button" class="obc-key obc-small obc-quiet" disabled={busy} onclick={() => onDuplicate(plan)}>Duplicate</button>
                            <button type="button" class="obc-key obc-small obc-quiet" onclick={() => onDownload(plan)}>Download</button>
                            <button type="button" class="obc-key obc-small obc-quiet" disabled={busy} onclick={() => onDelete(plan)}>Delete</button>
                        </div>
                    {/if}
                </li>
            {/each}
        </ul>
    {/if}
</section>

<style>
    /* A panel over the map, beside the side panel: it floats, so it has the ink outline. */
    .library { position: absolute; top: 12px; right: 12px; bottom: 12px; z-index: 40; box-sizing: border-box; width: min(440px, calc(100% - 24px)); overflow-y: auto; font: 14px var(--sans); }
    header { position: sticky; top: 0; z-index: 1; display: flex; align-items: center; gap: 12px; height: 48px; padding: 0 8px 0 16px; border-bottom: 1px solid var(--line); background: var(--panel); }
    h2 { margin: 0; font: 700 17px/1.3 var(--sans); }
    .close { display: grid; place-items: center; width: 28px; height: 28px; margin-left: auto; padding: 0; border: 0; border-radius: 4px; background: none; color: var(--ink-soft); cursor: pointer; transition: background-color var(--tint) var(--arrive); }
    .close:hover { background: var(--tan-1); color: var(--ink); }
    .storage, .empty { margin: 16px 16px 12px; color: var(--ink-soft); line-height: 1.5; }
    .import { margin: 0 16px; }
    .file { display: none; }
    .error { margin: 12px 16px; color: var(--coral); line-height: 1.5; }
    .gpx { display: grid; justify-items: start; gap: 8px; margin: 16px 16px 0; padding: 12px; }
    h3 { margin: 0; overflow-wrap: anywhere; font: 700 16px var(--sans); }
    ol { margin: 0; padding-left: 20px; color: var(--ink-soft); line-height: 1.5; overflow-wrap: anywhere; }
    ul { margin: 16px 0 0; padding: 0 8px 8px; list-style: none; }
    ul > li { padding: 8px 0; border-top: 1px solid var(--line); }
    .open { display: grid; gap: 4px; width: 100%; padding: 8px; border: 0; border-radius: var(--radius-control); background: none; color: var(--ink); font: inherit; text-align: left; cursor: pointer; transition: background-color var(--tint) var(--arrive); }
    .open:hover, .open[aria-current="true"] { background: var(--tan-1); }
    strong { overflow-wrap: anywhere; font-size: 16px; }
    span, small { color: var(--ink-soft); }
    span { font-family: var(--mono); font-size: 13px; }
    small { font-size: 12px; font-variant-numeric: tabular-nums; }
    .actions { display: flex; flex-wrap: wrap; gap: 4px; margin-top: 4px; padding: 0 2px; }
    form { display: flex; flex-wrap: wrap; gap: 8px; padding: 8px; }
    label { display: grid; gap: 5px; width: 100%; font-size: 13px; color: var(--ink-soft); }
    input { width: 100%; color: var(--ink); }
    /* The field draws its focus. */
    input:focus-visible { outline: none; }
    button:disabled:not(.obc-key) { opacity: .5; cursor: default; }
</style>
