<!-- The Home page: the view of the day with the search and the personal text, and a drawer of the newest routes or rides. -->
<script lang="ts">
    import { onMount } from 'svelte';
    import type { RideRecord, RouteRecord } from '../lib/library/records';
    import type { Library } from '../lib/library/store';
    import Drawer from './home/Drawer.svelte';
    import Personal from './home/Personal.svelte';
    import { homeText, type HomeText } from './home/personal';
    import Search from './home/Search.svelte';
    import View from './home/View.svelte';
    import { homeNow } from './home/views';
    import { rideItem, routeItem } from './routes/filter';

    let { library }: { library: Library; active: boolean } = $props();

    const READ_AFTER_MS = 200;
    const now = homeNow();
    let routes = $state.raw<RouteRecord[]>(), rides = $state.raw<RideRecord[]>(), text = $state.raw<HomeText>();
    let shown = $state(false), failure = $state(''), credits = $state<string[]>([]);
    const items = $derived([...routes?.map(route => routeItem(route)) ?? [], ...rides?.map(rideItem) ?? []].sort((a, b) => b.at - a.at));

    const start = $derived(text?.kind === 'start');
    const empty = $derived(start && !items.length);

    async function load() {
        try {
            const [nextRoutes, nextRides, active] = await Promise.all([library.routes(), library.rides(), library.state('active')]);
            [routes, rides, text, failure] = [nextRoutes, nextRides, homeText(nextRoutes, nextRides, active, now), ''];
        } catch (reason) {
            failure = reason instanceof Error ? reason.message : String(reason);
        }
    }

    // A cover reaches only its card.
    onMount(() => {
        void load();
        let timer: ReturnType<typeof setTimeout> | undefined;
        const stop = library.onChange(store => {
            if (store !== 'routes' && store !== 'rides' && store !== 'state') return;
            clearTimeout(timer);
            timer = setTimeout(load, READ_AFTER_MS);
        });
        return () => { stop(); clearTimeout(timer); };
    });
</script>

<div class="home">
    <section class="hero" class:shown class:start class:empty aria-label="Home">
        <View {now} cards={credits} bind:shown />
        {#if start}
            <header>
                <h1>{empty ? 'Where to?' : 'Where next?'}</h1>
                {#if empty}<p>Plan a day out or a longer trip by bike or on foot.</p>{/if}
            </header>
        {/if}
        <div class="search"><Search {items} /></div>
        {#if text}<Personal {library} {text} {empty} />{/if}
    </section>
    {#if failure}
        <p class="failure" role="alert">{failure}</p>
    {:else if routes && rides && items.length}
        <Drawer {library} {routes} {rides} bind:credits />
    {/if}
</div>

<style>
    .home {
        display: flex;
        flex-direction: column;
        height: 100%;
    }
    /* Reserve the view even while its image loads. */
    .hero {
        position: relative;
        display: flex;
        flex: 1 0 auto;
        flex-direction: column;
        justify-content: space-between;
        gap: 32px;
        min-height: 360px;
        padding: 28px 40px 58px;
        background: var(--parchment-2);
        color: var(--ink);
        /* The edge of a field or a card on the view, which does not follow the look. */
        --view-edge: rgb(28 27 20 / 0.5);
        --box-width: 340px;
        --caption-bottom: 26px;
    }
    /* The view is a photograph, the same in both looks, and so are the colours on it. */
    .hero.shown {
        background: rgb(58 70 64);
        color: rgb(255 255 255);
        text-shadow: 0 1px 2px rgb(0 0 0 / 0.45);
    }
    .shown :global(.obc-figs > .obc-fig) {
        border-color: rgb(255 255 255 / 0.4);
    }
    .shown :global(.obc-fig > span) {
        color: inherit;
    }
    .shown .search :global(.obc-field:not(:focus-within)) {
        border-color: var(--view-edge);
    }
    .hero > :global(.personal) {
        position: relative;
    }
    .hero.start {
        justify-content: center;
        gap: 16px;
    }
    .hero.empty {
        padding-left: clamp(40px, 7vw, 128px);
        padding-bottom: max(80px, 12vh);
    }
    header {
        position: relative;
    }
    h1 {
        margin: 0;
        font: 800 clamp(44px, 6vw, 80px)/1.04 var(--sans);
        letter-spacing: -0.03em;
    }
    header p {
        margin: 8px 0 6px;
        font-size: 20px;
        text-wrap: balance;
    }
    .search {
        position: relative;
        z-index: 2;
        width: min(520px, 100%);
    }
    .start .search, .start > :global(.personal) {
        width: min(440px, 100%);
    }
    .shown :global(.personal a:focus-visible), .shown :global(.personal button:focus-visible) {
        outline-color: rgb(255 255 255);
    }
    .failure {
        margin: 16px 20px;
        color: var(--coral);
    }
    /* The text keeps clear of the box of the view at the bottom right. */
    @media (min-width: 761px) {
        .start .search, .start header, .hero > :global(.personal) {
            max-width: min(640px, 100% - var(--box-width) - 32px);
        }
    }
    @media (max-width: 760px) {
        .home {
            height: auto;
        }
        .hero {
            justify-content: flex-start;
            min-height: 78vh;
            /* Reserve the caption and the drawer tabs before the landscape loads. */
            padding: 16px 16px 200px;
            gap: 24px;
            --caption-bottom: 42px;
        }
        .hero.start {
            justify-content: flex-start;
            padding-top: 36px;
        }
        .hero.empty {
            min-height: calc(100svh - var(--head-h) - 48px);
            padding: 8svh 16px 160px;
            --caption-bottom: 16px;
        }
        header p {
            font-size: 18px;
        }
    }
</style>
