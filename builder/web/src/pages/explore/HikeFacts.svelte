<!-- The facts of a row of the day-hike search, for its card: the shape in words, the wishes that it meets and misses, and
     the facts of the route. -->
<script lang="ts">
    import type { FactsPlace } from '../../lib/planner/signed-routes';
    import { formatDistance, formatHeight } from '../../lib/settings/format';
    import Icon from '../../lib/ui/Icon.svelte';
    import { ridge } from './characteristics';
    import type { Row } from './search';
    import { placeName, shapeText, snowText, wishLabel } from './words';

    let { row, highest, place }: {
        row: Row;
        /** The highest point of the route in metres, if known. */
        highest: number | null;
        place: (id: string) => FactsPlace | undefined;
    } = $props();

    const shape = $derived(shapeText(row));
    const wishes = $derived(row.met.length + row.missed.length + row.unknown.length > 0);
    const lines = $derived.by(() => {
        const facts = row.facts, snow = snowText(facts?.snow_free);
        const names = (facts?.places ?? []).map(([id]) => placeName(place(id)));
        const passes = names.length > 5 ? `${names.slice(0, 5).join(', ')} and ${names.length - 5} more` : names.join(', ');
        return [
            highest !== null && { icon: 'mountain', text: `Highest point ${formatHeight(highest)}` },
            facts && ridge(row) && { icon: 'route', text: `${formatDistance(facts.ridge_m!)} on ridges · longest stretch ${formatDistance(facts.ridge_longest_m!)}`
                + (facts.ridge_canopy_pct === undefined ? '' : ` · ${facts.ridge_canopy_pct}% wooded`) },
            snow && { icon: 'snow', text: snow },
            facts && { icon: 'paved', text: `${facts.paved_pct} % paved` +
                (row.record.made?.unknown ? ` · ${row.record.made.unknown} % unknown surface` : '') },
            row.record.made && { icon: 'hiking', text: `Difficulty mapped for ${row.record.made.graded} % of the hike` },
            facts?.canopy_pct !== undefined && { icon: 'tree', text: `${facts.canopy_pct} % forest` },
            facts?.big_road_pct !== undefined && facts.big_road_pct > 5 && { icon: 'quiet', text: `${facts.big_road_pct} % near big roads` },
            passes && { icon: 'pin', text: `Passes ${passes}` },
        ].filter(line => !!line);
    });
</script>

<div class="hike">
    {#if shape || wishes}
        <div class="words">
            {#if shape}<p>{shape}</p>{/if}
            {#if wishes}
                <p class="tags">
                    {#each row.met as wish (wish)}<span><Icon name="check" size={13} />{wishLabel(wish, place, true)}</span>{/each}
                    {#each row.missed as wish (wish)}<span class="no"><Icon name="close" size={11} /><span class="visually-hidden">{'no '}</span>{wishLabel(wish, place, true)}</span>{/each}
                    {#each row.unknown as wish (wish)}<span class="no"><span aria-hidden="true">?</span>{wishLabel(wish, place, true)}<span class="visually-hidden">{': no data'}</span></span>{/each}
                </p>
            {/if}
        </div>
    {/if}
    {#if lines.length}
        <ul>
            {#each lines as line (line.icon)}<li class:places={line.icon === 'pin'}><Icon name={line.icon} size={16} />{line.text}</li>{/each}
        </ul>
    {/if}
</div>

<style>
    .hike {
        display: flex;
        flex-direction: column;
        gap: 10px;
        font-size: 14px;
    }
    .words {
        display: flex;
        flex-direction: column;
        gap: 4px;
        color: var(--ink-soft);
    }
    p {
        margin: 0;
    }
    .tags {
        display: flex;
        flex-wrap: wrap;
        gap: 2px 12px;
        color: var(--ink);
    }
    .tags span {
        display: inline-flex;
        align-items: center;
        gap: 3px;
        white-space: nowrap;
    }
    .tags .no {
        color: var(--ink-faint);
    }
    /* Two columns of facts, one on a narrow card. */
    ul {
        display: grid;
        grid-template-columns: repeat(auto-fill, minmax(min(100%, max(240px, calc(50% - 9px))), 1fr));
        gap: 6px 18px;
        margin: 0;
        padding: 0;
        list-style: none;
    }
    li {
        display: flex;
        align-items: flex-start;
        gap: 8px;
        overflow-wrap: anywhere;
    }
    .places { grid-column: 1 / -1; }
    li :global(svg) {
        flex: none;
        margin-top: 2px;
        color: var(--ink-soft);
    }
</style>
