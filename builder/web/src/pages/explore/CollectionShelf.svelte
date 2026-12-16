<!-- A collection of the day routes: its heading and three cards. A card holds its cover only while it is near the view, so a
     list of shelves loads the covers that the rider sees and those of the next step. -->
<script module lang="ts">
    /** A card is near from 100 px above and below the view: the owner chose to load a little ahead over the fewest covers,
     * and 100 px is a wheel step of Chromium. `scrollMargin` moves the edges of the list and of the page; `rootMargin`
     * reaches only the page, where Chromium adds the two. A browser without `scrollMargin` loads a card when it shows. */
    const NEAR: IntersectionObserverInit & { scrollMargin: string } = { scrollMargin: '100px 0px' };
    // One observer for all cards, as the rows of `RouteRow.svelte`. A card that went has no entry, so a late answer of the
    // observer changes nothing.
    const cards = new WeakMap<Element, (near: boolean) => void>();
    let observer: IntersectionObserver | undefined;
</script>

<script lang="ts">
    import type { CatalogRecord, FactsPlace } from '../../lib/planner/signed-routes';
    import { formatDistance } from '../../lib/settings/format';
    import Icon from '../../lib/ui/Icon.svelte';
    import type { SignedItem } from '../routes/filter';
    import type { Collection } from './collections';
    import type { Row } from './search';
    import SignedPicture from './SignedPicture.svelte';
    import { accessSteps, hikeFigures, hikeGrade, SHAPE_WORDS } from './words';

    let { group, signedOf, place, opened, oncover, onopen, onall }: {
        group: Collection;
        signedOf: (record: CatalogRecord) => SignedItem;
        place: (id: string) => FactsPlace | undefined;
        opened?: Row;
        oncover: (credits: string[] | undefined) => void;
        onopen: (row: Row) => void;
        onall: () => void;
    } = $props();

    /** The cards near the view, by the id of their line. The list and a row of cards on a phone cut a card as the screen does. */
    let near = $state<Record<string, boolean>>({});
    function watch(node: HTMLElement, id: string) {
        observer ??= new IntersectionObserver(entries => {
            for (const { target, isIntersecting } of entries) cards.get(target)?.(isIntersecting);
        }, NEAR);
        cards.set(node, value => near[id] = value);
        observer.observe(node);
        return { destroy: () => { observer!.unobserve(node); cards.delete(node); delete near[id]; } };
    }
</script>

<section>
    <header>
        <div>
            <h2><Icon name={group.icon} size={20} />{group.title}</h2>
            <p>{group.description}</p>
        </div>
        <button type="button" class="obc-key obc-quiet obc-small" onclick={onall} aria-label="View all {group.count} in {group.title}">
            View all {group.count}<Icon name="arrow" size={15} />
        </button>
    </header>
    <div class="previews">
        {#each group.cards as row (row.record.id)}
            {@const item = signedOf(row.record)}
            {@const grade = hikeGrade(row)}
            {@const current = opened?.record.id === row.record.id && opened.shape === row.shape}
            <button type="button" class="row" data-line={item.id} aria-current={current} onclick={() => onopen(row)} use:watch={item.id}>
                <span class="picture">
                    <!-- The selected card holds its cover wherever it is. -->
                    <SignedPicture {item} {oncover} row held={near[item.id] || current} />
                    {#if row.record.made}<span class="generated">Generated</span>{/if}
                    {#if row.record.kind !== 'bicycle'}<span class="grade">{grade ?? 'Ungraded'}</span>{/if}
                </span>
                <strong title={item.name}>{item.name}</strong>
                <span class="figures">
                    {#each hikeFigures(row) as figure}
                        <span>
                            <span class="visually-hidden">{figure.label} </span>
                            {#if figure.climb}<Icon name="ascent" size={14} />{:else if figure.descent}<Icon name="descent" size={14} />{:else if figure.label !== 'Distance'}<Icon name="clock" size={14} />{/if}{figure.text}
                        </span>
                    {/each}
                </span>
                <span class="access">
                    {#if group.id === 'ridge'}
                        <span>{formatDistance(row.facts!.ridge_m!)} on ridges</span>
                    {:else if row.shape === 'back'}<span>{SHAPE_WORDS.back.tag}</span>{/if}
                    {#each accessSteps(row, place) as step}
                        <span>{#if step.park}<b>P</b>{:else if step.icon}<Icon name={step.icon} size={15} />{/if}{step.text}</span>
                    {/each}
                </span>
            </button>
        {/each}
    </div>
</section>

<style>
    section {
        margin: 0 10px;
        padding: 12px 0;
        border-bottom: 1px solid var(--line);
        container-type: inline-size;
    }
    header, h2, .figures, .access, .figures > span, .access span {
        display: flex;
        align-items: center;
        gap: 4px;
    }
    header {
        justify-content: space-between;
        margin-bottom: 8px;
    }
    header button { flex: none; }
    h2 { gap: 8px; margin: 0; font-size: 18px; line-height: 1.2; letter-spacing: -.02em; }
    p { margin: 2px 0 0; font-size: 13px; color: var(--ink-soft); }
    .previews { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 12px; }
    .row {
        display: flex;
        flex-direction: column;
        min-width: 0;
        gap: 3px;
        padding: 0;
        border: none;
        background: none;
        text-align: left;
        color: var(--ink);
        font: inherit;
        border-radius: var(--radius-frame);
    }
    .picture {
        position: relative;
        display: block;
        width: 100%;
        aspect-ratio: 2;
        overflow: hidden;
        border-radius: var(--radius-frame);
        margin-bottom: 2px;
    }
    .grade, .generated {
        position: absolute;
        bottom: 6px;
        left: 6px;
        border-radius: 3px;
        background: var(--panel);
        padding: 2px 6px;
        font-size: 12px;
        font-weight: 700;
    }
    .generated { left: auto; right: 6px; }
    strong {
        display: block;
        max-width: 100%;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
        font-size: 15px;
        line-height: 1.25;
    }
    .figures, .access { flex-wrap: wrap; gap: 2px 6px; font-size: 13px; }
    .figures { font: 700 12px/1.35 var(--mono); }
    .access { color: var(--ink-soft); }
    b { background: var(--water); color: var(--panel); padding: 0 3px; border-radius: 3px; }
    .row:is(:hover, :global([data-hover]), [aria-current="true"]) .picture { box-shadow: 0 0 0 3px var(--amber); }
    /* Each shelf gets half the list, less its heading, figures and spacing. */
    @media (min-width: 761px) {
        .picture { max-height: clamp(72px, 50cqh - 148px, 120px); }
    }
    @container (width < 540px) {
        .previews { display: flex; overflow-x: auto; scroll-snap-type: x proximity; margin: -4px; padding: 4px; }
        .row { flex: 0 0 min(78%, 240px); scroll-snap-align: center; }
    }
</style>
