<script lang="ts">
    import { untrack } from 'svelte';
    import Icon from '../../lib/ui/Icon.svelte';
    import Menu from '../../lib/ui/Menu.svelte';
    import { planTitle, type Trip } from '../../lib/planner/editor';

    let { trip, name, stored, canSave, canUndo, canRedo, onUndo, onRedo, onSave, onRename, more, ready, busy = false }: {
        trip: Trip;
        name: string;
        /** The route has a record in the library: its title renames it, and with no changes it is "Saved". */
        stored: boolean;
        canSave: boolean;
        ready: boolean;
        canUndo: boolean;
        canRedo: boolean;
        onUndo: () => void;
        onRedo: () => void;
        /** Saves the route, and tells whether it did. */
        onSave: () => Promise<boolean>;
        onRename: () => void;
        /** The items of the "More" menu. */
        more: { label: string; disabled?: boolean; rule?: boolean; run: () => void }[];
        /** The router works on the line: a bar runs under the row. */
        busy?: boolean;
    } = $props();

    /** How long the key stays lit as the answer to a save. */
    const ANSWER_MS = 1500;
    const title = $derived(name || planTitle(trip));
    let answering = $state(false);
    let answer: ReturnType<typeof setTimeout> | undefined;
    // A stored route has changes to save exactly when it can be saved.
    const saved = $derived(answering || (stored && !canSave));
    $effect(() => () => clearTimeout(answer));
    // A change ends the answer at once.
    $effect(() => {
        if (canSave) untrack(() => { clearTimeout(answer); answering = false; });
    });

    async function save() {
        if (!ready || !canSave || !await onSave()) return;
        clearTimeout(answer);
        answering = true;
        answer = setTimeout(() => answering = false, ANSWER_MS);
    }
</script>

<div class="trip-bar" inert={!ready}>
    <h1>{#if stored}<button type="button" class="rename" {title} aria-haspopup="dialog" onclick={onRename}>{title}</button>{:else}<span {title}>{title}</span>{/if}</h1>
    <button type="button" class="obc-key obc-square" disabled={!canUndo} onclick={onUndo} aria-label="Undo" title="Undo"><Icon name="undo" /></button>
    <button type="button" class="obc-key obc-square" disabled={!canRedo} onclick={onRedo} aria-label="Redo" title="Redo"><Icon name="redo" /></button>
    <div class="save">
        <!-- One key that stays in the page, so it keeps the focus after a save. Both words hold their place, so the key
             keeps its width when the word swaps. Lit while it answers a save, off while there is nothing to save. -->
        <button type="button" class="obc-key obc-amber" aria-disabled={!answering && (!ready || !canSave)} onclick={save}>
            <span aria-hidden={saved}>Save</span><span aria-hidden={!saved}><Icon name="check" size={16} />Saved</span>
        </button>
        <Menu label="More" items={more} buttonClass="obc-key" />
    </div>
    {#if busy}<div class="busy obc-busy" role="status"><span class="sr-only">Calculating route…</span></div>{/if}
</div>

<style>
    .trip-bar {
        position: relative;
        display: flex;
        align-items: center;
        gap: 8px;
        flex: none;
        height: 56px;
        padding: 0 20px;
        border-bottom: 1px solid var(--line);
        background: var(--parchment);
    }
    h1 {
        display: flex;
        flex: 1;
        min-width: 0;
        margin: 0 auto 0 0;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
        font: 700 21px/1.3 var(--sans);
    }
    h1 > * {
        min-width: 0;
        overflow: hidden;
        text-overflow: ellipsis;
    }
    .rename {
        margin: 0 -6px;
        padding: 2px 6px;
        white-space: nowrap;
        border: 0;
        border-radius: var(--radius-control);
        background: none;
        color: inherit;
        font: inherit;
        text-align: left;
        transition: background-color var(--tint) var(--arrive);
    }
    .rename:hover { background: var(--tan-1); }
    .save {
        display: flex;
        align-items: center;
        gap: 8px;
        margin-left: 8px;
    }
    .save > .obc-key {
        display: inline-grid;
        padding: 0 20px;
    }
    .save > .obc-key > span {
        display: inline-flex;
        grid-area: 1 / 1;
        align-items: center;
        justify-content: center;
        gap: 6px;
        transition: opacity var(--tint) var(--arrive);
    }
    .save > .obc-key > [aria-hidden="true"] { opacity: 0; }
    /* The line under the row runs while the router works. */
    .busy {
        position: absolute;
        right: 0;
        bottom: -1px;
        left: 0;
    }
    /* On a phone the keys are small, so the name of the route keeps room in the one row. */
    @media (max-width: 760px) {
        .trip-bar { gap: 6px; padding: 0 12px; }
        h1 { font-size: 18px; }
        .save { gap: 6px; margin-left: 0; }
        .trip-bar :global(.obc-key) { height: 32px; font-size: 14px; }
        .trip-bar .obc-square { width: 32px; }
        .save > .obc-key { padding: 0 12px; }
    }
    .sr-only {
        position: absolute;
        width: 1px;
        height: 1px;
        overflow: hidden;
        clip-path: inset(50%);
        white-space: nowrap;
    }
</style>
