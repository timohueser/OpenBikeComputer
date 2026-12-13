<!-- The newest routes or tracks, with tabs on the top edge of the drawer. -->
<script lang="ts">
    import type { RideRecord, RouteRecord } from '../../lib/library/records';
    import type { Library } from '../../lib/library/store';
    import Icon from '../../lib/ui/Icon.svelte';
    import Tabs from '../../lib/ui/Tabs.svelte';
    import { RECORDED, ROUTES } from '../../lib/routes';
    import { rideItem, routeItem } from '../routes/filter';
    import ItemCard from './ItemCard.svelte';

    let { library, routes, rides, credits = $bindable([]) }: {
        library: Library;
        routes: RouteRecord[];
        rides: RideRecord[];
        /** The credits of the pictures of the shown cards. */
        credits?: string[];
    } = $props();

    type Kind = 'routes' | 'rides';
    const CARDS = 6;
    let chosen = $state<Kind>('routes');
    const kind: Kind = $derived(rides.length && (chosen === 'rides' || !routes.length) ? 'rides' : 'routes');
    const items = $derived((kind === 'rides' ? rides.map(rideItem) : routes.map(route => routeItem(route))).sort((a, b) => b.at - a.at).slice(0, CARDS));
    const count = $derived(kind === 'rides' ? rides.length : routes.length);
    const NAMES = { routes: 'Your routes', rides: 'Your tracks' } as const;
    const tabs = $derived((['routes', 'rides'] as const).filter(value => (value === 'rides' ? rides : routes).length).map(value => ({ value, label: NAMES[value] })));
    let byCard = $state<Record<string, string[]>>({});
    $effect(() => { credits = [...new Set(items.flatMap(item => byCard[item.id] ?? []))]; });
</script>

<section class="drawer" aria-label={NAMES[kind]}>
    <Tabs label="Planned or recorded" options={tabs} value={kind} onChange={next => chosen = next} controls="home-items" />
    <div class="row" id="home-items" role="tabpanel" aria-label={NAMES[kind]}>
        <ul class="cards">
            {#each items as item (item.id)}
                <ItemCard {library} {item} oncredits={list => { if (JSON.stringify(list) !== JSON.stringify(byCard[item.id] ?? [])) byCard[item.id] = list; }} />
            {/each}
        </ul>
        <a class="all" href={kind === 'rides' ? RECORDED : ROUTES.routes}>
            All {kind === 'rides' ? 'tracks' : 'routes'} ({count.toLocaleString('en')}) <Icon name="arrow" size={16} />
        </a>
    </div>
</section>

<style>
    .drawer {
        position: relative;
        display: flex;
        flex: none;
        flex-direction: column;
        gap: 10px;
        padding: 16px 40px 18px;
        border-top: 1px solid var(--line-strong);
        background: var(--panel);
    }
    /* The tabs are larger than elsewhere and stand on the top edge; the open one covers the edge under it. */
    .drawer > :global([role="tablist"]) {
        position: absolute;
        bottom: calc(100% + 1px);
        left: 40px;
    }
    .drawer :global([role="tab"]) {
        height: 32px;
        border-color: var(--line-strong);
        font-size: 15px;
    }
    .drawer :global([role="tab"][aria-selected="true"]) {
        height: 35px;
        margin-bottom: -1px;
    }
    /* The link to all stays in view beside the cards, which scroll where they do not fit. */
    .row {
        display: flex;
        gap: 12px;
    }
    .all {
        display: flex;
        flex: none;
        align-items: center;
        gap: 4px;
        padding: 0 6px 0 10px;
        color: var(--ink);
        font-size: 14px;
        font-weight: 600;
        line-height: 1.3;
        text-decoration: underline var(--line-strong);
        text-underline-offset: 3px;
    }
    .all:hover {
        text-decoration-color: currentColor;
    }
    .cards {
        display: grid;
        min-width: 0;
        grid-auto-columns: clamp(190px, 19vw, 280px);
        grid-auto-flow: column;
        gap: 12px;
        margin: 0;
        padding: 0 0 4px;
        overflow-x: auto;
        list-style: none;
    }
    @media (max-width: 760px) {
        .drawer {
            padding: 12px 16px 16px;
        }
        .drawer > :global([role="tablist"]) {
            left: 16px;
        }
        /* The cards take the whole width; the link to all stands over them, at the right. */
        .row {
            flex-direction: column;
            gap: 8px;
        }
        .all {
            order: -1;
            align-self: flex-end;
            padding: 0;
        }
    }
</style>
