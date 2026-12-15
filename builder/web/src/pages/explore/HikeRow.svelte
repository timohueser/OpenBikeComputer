<!-- A row of the day-hike search: one route in one shape, with the figures of that shape, its shape and grade as tags,
     the way there, and each nice wish, with a tick when the row meets it. -->
<script lang="ts">
    import type { FactsPlace } from '../../lib/planner/signed-routes';
    import Icon from '../../lib/ui/Icon.svelte';
    import type { SignedItem } from '../routes/filter';
    import MiniProfile from '../routes/MiniProfile.svelte';
    import RouteRow from '../routes/RouteRow.svelte';
    import type { Row, Wish } from './search';
    import SignedPicture from './SignedPicture.svelte';
    import { accessSteps, hikeFigures, hikeGrade, SHAPE_WORDS, wishLabel } from './words';

    let { row, item, nice, place, current, onclick, oncover }: {
        row: Row;
        /** The item of the route of the row. */
        item: SignedItem;
        /** The nice wishes of the search. */
        nice: Wish[];
        place: (id: string) => FactsPlace | undefined;
        current: boolean;
        onclick: () => void;
        oncover: (credits: string[] | undefined) => void;
    } = $props();

    const steps = $derived(accessSteps(row, place));
    const tags = $derived([SHAPE_WORDS[row.shape].tag, hikeGrade(row), row.record.made && 'Generated'].filter(tag => !!tag));
</script>

{#snippet profile()}<MiniProfile summary={item.profile!} back={row.shape === 'back'} reverse={row.reverse} />{/snippet}

<RouteRow profile={item.profile ? profile : undefined} name={item.name} {current} line={item.id} {onclick} figures={hikeFigures(row)}>
    {#snippet picture()}<SignedPicture {item} {oncover} row />{/snippet}
    <!-- The line of the tags, as the one of `RouteRow`, with the way there after them. -->
    <span class="line tags">
        {#each tags as tag, i (i)}{i ? ' ' : ''}<span class="obc-tag">{tag}</span>{/each}{#each steps as step, i (i)}{' '}<span class="step">
            {#if step.park}<span class="park" aria-hidden="true">P</span>{:else if step.icon}<Icon name={step.icon} size={15} />{/if}{step.text}
        </span>{/each}
    </span>
    {#if nice.length}
        <span class="line ticks">
            {#each nice as wish (wish)}
                {@const met = row.met.includes(wish)}
                {@const unknown = row.unknown.includes(wish)}
                <span class:met>
                    {#if met}<Icon name="check" size={13} />{:else if unknown}<span aria-hidden="true">?</span>{:else}<Icon name="close" size={11} /><span class="visually-hidden">{'no '}</span>{/if}{wishLabel(wish, place, true)}{#if unknown}<span class="visually-hidden">{': no data'}</span>{/if}
                </span>
            {/each}
        </span>
    {/if}
</RouteRow>

<style>
    .line {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 4px 6px;
        color: var(--ink-soft);
        font-size: 13px;
    }
    .tags {
        margin-top: 3px;
    }
    .step, .ticks span {
        display: inline-flex;
        align-items: center;
        gap: 5px;
        min-width: 0;
        overflow-wrap: anywhere;
    }
    .step + .step::before {
        content: "›";
        margin-right: 1px;
    }
    .park {
        display: inline-grid;
        flex: none;
        place-items: center;
        width: 15px;
        height: 15px;
        border-radius: 3px;
        background: var(--water);
        color: var(--panel);
        font: 700 10px/1 var(--sans);
    }
    .ticks {
        gap: 2px 10px;
    }
    .ticks span {
        gap: 3px;
    }
    /* A wish that the row misses or has no data for is faint. */
    .ticks span:not(.met) {
        color: var(--ink-faint);
    }
    .ticks .met {
        color: var(--ink);
    }
</style>
