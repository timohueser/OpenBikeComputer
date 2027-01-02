<script lang="ts">
    import Icon from '../../lib/ui/Icon.svelte';
    import { noteDistance } from '../../lib/planner/route-closures';
    import type { RouteNote } from '../../lib/planner/route-notes';
    import { distanceIn } from '../../lib/settings/format';
    import { settings } from '../../lib/settings/settings.svelte';
    import { unfold } from '../../lib/ui/motion';

    let { notes, shown, onShow, onPreview }: { onPreview?: (note?: RouteNote) => void; notes: RouteNote[]; shown?: RouteNote; onShow: (note: RouteNote) => void } = $props();
    let open = $state(false);
    $effect(() => {
        void [notes, open];
        return () => onPreview?.();
    });
    const icons = { access: 'lock', alpine: 'mountain', gap: 'flag', mainroad: 'car', unrouted: 'flag' };
    const summary = $derived.by(() => {
        // The label of a main road takes two lines, and how long it is says more.
        if (notes.length === 1) return notes[0].kind === 'mainroad' ? `${noteDistance(notes[0].length!)} on a main road` : notes[0].label;
        const counts = new Map<RouteNote['kind'], number>();
        for (const { kind } of notes) counts.set(kind, (counts.get(kind) ?? 0) + 1);
        return [...counts].map(([kind, n]) => {
            const s = n === 1 ? '' : 's';
            return { access: `${n} access warning${s}`, alpine: `${n} alpine path${s}`,
                gap: `${n} route gap${s}`, mainroad: `${n} stretch${n === 1 ? '' : 'es'} on a main road`, unrouted: `${n} section${s} with no legal path` }[kind];
        }).join(' · ');
    });
    const along = (km: number) => distanceIn(km * 1000).toFixed(1);
    // A merged note whose start and end print the same shows its length instead.
    function place(note: RouteNote) {
        const from = along(note.km), to = note.end === undefined ? undefined : along(note.end);
        return `${settings.units} ${from}${to && to !== from ? ` – ${to}` : note.length !== undefined ? ` · ${noteDistance(note.length)}` : ''}`;
    }
</script>

{#if notes.length}
    <div class="route-notes">
        <button type="button" class="toggle" aria-expanded={open} onclick={() => open = !open}>
            <Icon name="warning" size={20} /><span>{summary}</span><Icon name={open ? 'down' : 'chevron'} size={16} />
        </button>
        {#if open}
            <ul transition:unfold>
                {#each notes as note}
                    <li><button type="button" class="note" aria-pressed={note === shown}
                        onpointerenter={event => { if (event.pointerType !== 'touch') onPreview?.(note); }}
                        onpointerleave={() => onPreview?.()}
                        onfocus={event => { if (event.currentTarget.matches(':focus-visible')) onPreview?.(note); }}
                        onblur={() => onPreview?.()} onclick={() => onShow(note)}>
                        <Icon name={icons[note.kind]} size={16} /><span>{note.label}</span><small>{place(note)}</small>
                    </button></li>
                {/each}
            </ul>
        {/if}
    </div>
{/if}

<style>
    /* A row of the frame of rows in the side panel, under the preferences. */
    .route-notes { border-top: 1px solid var(--line); }
    button { display: flex; align-items: center; width: 100%; border: 0; background: none; color: var(--ink); font: inherit; text-align: left; cursor: pointer; transition: background-color var(--tint) var(--arrive); }
    button:hover, .note[aria-pressed="true"] { background: var(--tan-1); }
    button:focus-visible { outline: 2px solid var(--ink); outline-offset: -2px; }
    button :global(svg) { flex: none; }
    span { flex: 1; min-width: 0; }
    .toggle { gap: 10px; min-height: 42px; padding: 0 12px; font-weight: 700; }
    .toggle > :global(svg:last-child) { color: var(--ink-faint); }
    ul { margin: 0; padding: 0 0 4px; list-style: none; }
    .note { gap: 10px; min-height: 34px; padding: 6px 12px 6px 42px; font-size: 14px; }
    .note > :global(svg) { color: var(--ink-soft); }
    small { font: 12px var(--mono); color: var(--ink-soft); white-space: nowrap; }
</style>
