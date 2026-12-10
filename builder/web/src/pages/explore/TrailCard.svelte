<!-- The card of the selected trail over the map: its far line, its mark and name, its shape, its stages and its kind, its
     numbers, the profile of the whole trail, the strip of its parts and the credit of its source. The name opens the page
     of the trail. -->
<script module lang="ts">
    import type { TrailEntry } from '../../lib/planner/signed-routes';
    import { signedNumbers } from './SignedCard.svelte';
    import { stageCount, ridingOrder, defaultStretch, loopStart, moveHandle } from './strip';

    /** The second line of a row of the far list. A far file does not say which stages the catalog holds. */
    export const trailParts = (entry: TrailEntry) => [...signedNumbers(entry), entry.loop && 'Loop', stageCount(entry.stage_count)];
</script>

<script lang="ts">
    import { onDestroy } from 'svelte';
    import { formatDistance, formatHeight } from '../../lib/settings/format';
    import Icon from '../../lib/ui/Icon.svelte';
    import type { TrailPart } from '../../lib/planner/signed-routes';
    import TrailMarker from '../../components/planner/TrailMarker.svelte';
    import { routeColor } from '../../lib/planner/route-colors';
    import type { CatalogRecord } from '../../lib/planner/signed-routes';
    import type { TrailItem } from '../routes/filter';
    import RouteCard from '../routes/RouteCard.svelte';
    import { kindName } from './SignedCard.svelte';
    import SignedPicture from './SignedPicture.svelte';
    import StageStrip from './StageStrip.svelte';
    import { catalog } from '../../lib/planner/route-catalog';
    import { loadStageRecords, trailHref } from './trail-page';

    let { about: trail, item, record, failed, opener, onplan, onclose }: {
        /** The record or the far entry of the trail. */
        about: CatalogRecord | TrailEntry;
        /** The trail of the far files, for the picture. */
        item?: TrailItem;
        /** The record of the trail: first that of a cell file if there is one, then the whole record. */
        record?: CatalogRecord;
        failed: boolean;
        opener?: number;
        onplan: (record: CatalogRecord, parts: TrailPart[], reverse: boolean, loop: boolean, active: () => boolean) => Promise<void>;
        onclose: () => void;
    } = $props();

    // The count waits for the parts: before them it cannot say how many stages the catalog holds.
    const count = $derived(!!record?.parts && stageCount(trail.stage_count, record.parts));
    // The entries of `trail_profile_m` are at equal shares of the trail: on a line of equal steps, MiniProfile places them so.
    const profile = $derived(record?.trail_profile_m && { line: record.trail_profile_m.flatMap((_, i) => [i / 1000, 0]), heights: record.trail_profile_m });

    let reverse = $state(false), first = $state<number>();
    const parts = $derived(ridingOrder(record?.parts ?? [], reverse, first));
    let range = $derived(defaultStretch(parts, opener));
    const selected = $derived(range ? parts.slice(range[0], range[1] + 1) : []);
    const numbered = $derived((trail.stage_count ?? 0) >= 2);
    const start = $derived(selected[0]?.stage), end = $derived(selected.at(-1)?.stage);
    // The small trail record has ascent in record order. Only a backwards part needs its cell for descent.
    const gain = () => selected.reduce((sum, p) => sum + (p.missing ? 0 : !!p.backwards !== reverse
        ? catalog.record(p.id)?.descent_m ?? NaN : p.ascent_m ?? 0), 0);
    let ascent = $derived.by(gain);
    $effect(() => {
        if (Number.isFinite(ascent)) return;
        let current = true;
        void loadStageRecords(selected.filter(p => !!p.backwards !== reverse)).then(() => {
            const value = gain();
            if (current && Number.isFinite(value)) ascent = value;
        }).catch(() => { /* Keep the distance visible if the climb is unavailable. */ });
        return () => { current = false; };
    });
    const caption = $derived([start === undefined ? '' : start === end ? `Stage ${start}` : `Stages ${start}–${end}`,
        formatDistance(selected.reduce((sum, p) => sum + (p.length_m ?? 0), 0)),
        Number.isFinite(ascent) && `${formatHeight(ascent)} up`].filter(Boolean).join(' · '));
    let busy = $state(false), loadFailed = $state(false), alive = true;
    onDestroy(() => { alive = false; });

    function turn() {
        const n = parts.length, current = range!;
        first = ((first ?? (reverse ? n - 1 : 0)) + (reverse ? 1 : -1) + n) % n;
        reverse = !reverse;
        range = [n - 1 - current[1], n - 1 - current[0]];
    }

    function pick(i: number) {
        if (trail.loop) {
            const n = parts.length;
            i = loopStart(parts, i);
            first = ((first ?? (reverse ? n - 1 : 0)) + (reverse ? -i : i) + n) % n;
            range = defaultStretch(parts);
        } else {
            range = moveHandle(parts, [i, i], 1, parts.length - 1);
        }
    }

    async function plan() {
        if (!record || !range || busy) return;
        busy = true;
        loadFailed = false;
        try { await onplan(record, selected, reverse, trail.loop && selected.length === parts.length && !parts.some(p => p.jump), () => alive); }
        catch { loadFailed = true; }
        finally { busy = false; }
    }
</script>

<RouteCard name={trail.name ?? trail.ref ?? ''} href={trailHref(trail.id)} meta={[trail.loop ? 'Loop' : 'One way', count, kindName(trail)]} numbers={signedNumbers(trail)}
    {profile} failure={loadFailed ? 'The stages could not load. Try again.' : failed ? 'The trail could not load.' : undefined} more={record?.parts || record?.credit ? more : undefined} {onclose}>
    {#snippet picture()}{#if item}<SignedPicture {item} />{/if}{/snippet}
    {#snippet buttons()}
        {#if range}<button type="button" class="obc-key obc-amber" disabled={busy} aria-busy={busy} onclick={plan}>
            {busy ? 'Loading stages…' : loadFailed ? 'Retry' : numbered ? 'Plan these stages' : 'Plan this route'}</button>{/if}
    {/snippet}
    {#snippet mark()}<TrailMarker symbol={trail.symbol} ref={trail.ref} />{/snippet}
</RouteCard>

{#snippet more()}
    {#if parts.length}
        <div class="picker" inert={busy}>
            <StageStrip {parts} {numbered} color={routeColor(trail.id)} {range} loop={trail.loop}
                onmove={(side, target) => range = moveHandle(parts, range!, side, target)} onpick={pick} />
            {#if range}<div class="summary"><span>{caption}</span>
                <button type="button" title="Reverse direction" aria-label="Reverse direction" aria-pressed={reverse} onclick={turn}>
                    <Icon path="M3 7h17m-4-4 4 4-4 4M21 17H4m4-4-4 4 4 4" size={17} />
                </button></div>{/if}
        </div>
    {/if}
    {#if record?.credit}<p class="credit">Route data: {record.credit}</p>{/if}
{/snippet}

<style>
    .picker { position: relative; z-index: 1; }
    .summary { display: flex; align-items: center; justify-content: space-between; gap: 8px; color: var(--ink-soft); font-size: 13px; }
    .summary button { display: grid; place-items: center; border: 0; border-radius: 4px; background: none; color: var(--ink); min-width: 32px; height: 28px; cursor: pointer; }
    .summary button:hover { background: var(--parchment-2); }
    .credit {
        margin: 8px 0 0;
        color: var(--ink-soft);
        font-size: 13px;
    }
</style>
