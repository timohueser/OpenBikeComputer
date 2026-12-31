<!-- The rides on the trainer: the one that waits to go on, the routes to ride, and the past rides. -->
<script lang="ts">
    import { onMount, untrack, type Snippet } from 'svelte';
    import Cover from '../../lib/covers/Cover.svelte';
    import type { RideRecord, RouteListing } from '../../lib/library/records';
    import type { Library } from '../../lib/library/store';
    import { ROUTES } from '../../lib/routes';
    import { formatDistance, formatHeight, unitApart } from '../../lib/settings/format';
    import { canRide, indoor, rideIndoors, unfinished } from '../../lib/trailview/ride/indoor';
    import { hours } from '../../lib/ui/figure';
    import { unfold } from '../../lib/ui/motion';
    import { deleted as handed, fresh } from './fresh.svelte';
    import MiniProfile from './MiniProfile.svelte';
    import PageHead from './PageHead.svelte';
    import RouteRow from './RouteRow.svelte';
    import { dayText } from './rows';

    let { library, tabs, deleted }: { library: Library; tabs: Snippet; /** The ride that the rider deleted on its page. */ deleted?: typeof handed.entry } = $props();

    const READ_AFTER_MS = 200;
    /** The routes that show before the rider asks for all. */
    const FIRST = 8;
    let rides = $state.raw<RideRecord[]>(), saved = $state.raw<RouteListing[]>([]), ridden = $state.raw<RouteListing[]>([]);
    let gone = $state.raw(untrack(() => deleted)), all = $state(false), failure = $state(''), unread = $state('');
    let undoKey = $state<HTMLButtonElement>();
    const lineId = $props.id();

    const past = $derived([...rides ?? []].sort((a, b) => b.summary.start - a.summary.start));
    const rideable = $derived(saved.filter(({ plan, summary }) => plan && summary && summary.bike !== 'hiking'));
    /** A route that was never saved, or that has another line since or is deleted, is still among the ridden copies. */
    const open = $derived(canRide() ? unfinished(past, [...rideable, ...ridden]) : undefined);
    const left = $derived(open && unitApart(formatDistance(open.route.summary!.lengthM - open.at)));
    const routes = $derived(canRide() ? [...rideable].sort((a, b) => b.updatedAt - a.updatedAt) : []);
    const shown = $derived(all ? routes : routes.slice(0, FIRST));
    /** Five or six cards make rows of three: four in a row would leave one or two alone in the last. */
    const columns = $derived(shown.length === 5 || shown.length === 6 ? 3 : 4);

    let revision = 0;
    async function load() {
        const run = ++revision;
        try {
            const [nextRides, copies, plans] = await Promise.all([indoor.rides(), indoor.routeList(), library.routeList()]);
            if (run === revision) [rides, ridden, saved, unread] = [nextRides, copies.routes, plans.routes, ''];
        } catch (reason) {
            if (run === revision) unread = reason instanceof Error ? reason.message : String(reason);
        }
    }

    async function act(work: () => Promise<unknown>) {
        failure = '';
        try { await work(); } catch (reason) { failure = reason instanceof Error ? reason.message : String(reason); }
    }
    const start = (route: RouteListing) => act(async () => rideIndoors((await (ridden.includes(route) ? indoor : library).route(route.id))!));

    onMount(() => {
        // The key "Delete" went with the page of the ride.
        undoKey?.focus();
        void load();
        let timer: ReturnType<typeof setTimeout> | undefined;
        const stops = [indoor, library].map(home => home.onChange(store => {
            if (store !== 'routes' && store !== 'rides') return;
            if (home === indoor) gone = undefined;
            clearTimeout(timer);
            timer = setTimeout(load, READ_AFTER_MS);
        }, true));
        return () => { revision++; stops.forEach(stop => stop()); clearTimeout(timer); };
    });
</script>

<PageHead title="Indoor" {tabs} />
<div class="body">
    {#if failure || unread}<p class="failure" role="alert">{failure || unread}</p>{/if}
    {#if gone}
        {@const { name, undo } = gone}
        <!-- A status that comes filled may go unspoken, so "Undo" carries its text too. -->
        <p class="obc-line" role="status" transition:unfold><span id={lineId}>{name} was deleted.</span><button bind:this={undoKey} type="button" aria-describedby={lineId} onclick={() => act(undo)}>Undo</button></p>
    {/if}
    {#if open && left}
        <section class="open obc-float" aria-label="Ride on">
            <div class="picture"><Cover library={indoor} id={open.ride.key} place="card" /></div>
            <div class="text">
                <h2>{open.route.name}</h2>
                <div class="profile"><MiniProfile summary={open.route.summary!} done={open.at / open.route.summary!.lengthM} /></div>
                <p><strong>{left[0]}</strong> {left[1]} left</p>
                <button type="button" class="obc-key obc-amber" onclick={() => start(open.route)}>Ride on</button>
            </div>
        </section>
    {/if}
    {#if routes.length}
        <h2>Your routes</h2>
        <ul class="routes" style:--columns={columns}>
            {#each shown as route (route.id)}
                <li>
                    <div class="picture"><Cover {library} id={route.id} place="card" /></div>
                    <h3 title={route.name}>{route.name}</h3>
                    <span>{formatDistance(route.summary!.lengthM)} · {formatHeight(route.summary!.climbM)} up</span>
                    <button type="button" class="obc-key" aria-label={`Ride ${route.name}`} onclick={() => start(route)}>Ride</button>
                </li>
            {/each}
        </ul>
        {#if !all && routes.length > FIRST}<button type="button" class="obc-key obc-quiet more" onclick={() => all = true}>Show all {routes.length}</button>{/if}
    {/if}
    {#if past.length}
        <h2>Past rides</h2>
        <ul class="past">
            {#each past as { key, name, summary } (key)}
                <li class:fresh={fresh.has(key)}><RouteRow {name} current={false} fresh={fresh.has(key)} onclick={() => location.hash = `${ROUTES.indoor}/${key}`}
                    figures={[{ text: hours(summary.movingS) }, { text: formatDistance(summary.lengthM) }, { text: formatHeight(summary.climbM), climb: true }]}>
                    {#snippet picture()}<Cover library={indoor} id={key} />{/snippet}
                    <span class="when">{dayText(summary.start * 1000)}</span>
                </RouteRow></li>
            {/each}
        </ul>
    {:else if rides && !routes.length}
        <div class="empty">
            <h2>Ride your routes at home</h2>
            <p>Plan a route, put the bike on a smart trainer, and ride the road in TrailView.</p>
            <a class="obc-key obc-amber" href={`${ROUTES.planner}/new`}>New route</a>
        </div>
    {/if}
</div>

<style>
    .body {
        display: flex;
        flex-direction: column;
        gap: 14px;
        max-width: 1120px;
        margin: 0 auto;
        padding: 20px 24px 32px;
    }
    .failure {
        margin: 0;
        color: var(--coral);
    }
    h2 {
        margin: 18px 0 0;
        font: 800 18px/1.3 var(--sans);
    }
    h2:first-child {
        margin-top: 0;
    }
    h3 {
        margin: 0;
        overflow: hidden;
        font: 700 16px/1.3 var(--sans);
        text-overflow: ellipsis;
        white-space: nowrap;
    }
    ul {
        margin: 0;
        padding: 0;
        list-style: none;
    }
    .open {
        display: grid;
        grid-template-columns: 2fr 3fr;
        overflow: hidden;
        min-height: 240px;
        background: var(--panel);
    }
    .open .picture {
        position: relative;
        border-right: 1.5px solid var(--ink);
    }
    .open .picture > :global(*) {
        position: absolute;
        inset: 0;
        width: 100%;
        height: 100%;
    }
    .open .text {
        display: grid;
        grid-template-columns: 1fr auto;
        align-content: space-between;
        align-items: end;
        gap: 14px;
        padding: 18px 20px 20px;
    }
    .open h2, .profile {
        grid-column: 1 / -1;
    }
    .open h2 {
        display: -webkit-box;
        overflow: hidden;
        margin: 0;
        font-size: 26px;
        line-height: 1.2;
        letter-spacing: -.01em;
        text-wrap: balance;
        -webkit-box-orient: vertical;
        -webkit-line-clamp: 2;
        line-clamp: 2;
    }
    .profile {
        height: 76px;
    }
    .open p {
        display: flex;
        align-items: baseline;
        gap: 2px;
        margin: 0;
        font: 400 16px/1 var(--mono);
    }
    .open strong {
        font-size: 28px;
        font-variant-numeric: tabular-nums;
    }
    .open .obc-key {
        min-width: 160px;
        height: 46px;
        font-size: 18px;
    }
    .routes {
        display: grid;
        grid-template-columns: repeat(var(--columns), minmax(0, 1fr));
        gap: 22px 16px;
    }
    /* The key covers its card. */
    .routes li {
        position: relative;
        display: grid;
        grid-template-columns: minmax(0, 1fr) auto;
        gap: 2px 12px;
    }
    .routes .picture {
        grid-column: 1 / -1;
        aspect-ratio: 32 / 15;
        margin-bottom: 6px;
        overflow: hidden;
        border: 1px solid var(--line);
        border-radius: var(--radius-frame);
        background: var(--tan-1);
    }
    .routes span {
        grid-row: 3;
        color: var(--ink-soft);
        font: 13px/1.4 var(--mono);
    }
    .routes .obc-key {
        grid-row: 2 / 4;
        grid-column: 2;
        align-self: center;
    }
    .routes .obc-key::after {
        position: absolute;
        inset: 0;
        content: '';
    }
    .more {
        align-self: start;
    }
    .past {
        --row-picture-width: 96px;
        --row-picture-height: 64px;
    }
    .past li {
        position: relative;
    }
    .past .fresh {
        background: var(--tan-1);
    }
    .when {
        position: absolute;
        top: 50%;
        right: 10px;
        translate: 0 -50%;
        color: var(--ink-soft);
        font-size: 13px;
        white-space: nowrap;
    }
    @media (max-width: 900px) {
        .routes {
            grid-template-columns: repeat(2, minmax(0, 1fr));
        }
        .routes .picture {
            aspect-ratio: 5 / 2;
        }
    }
    /* A narrow row has no room beside its figures. */
    @media (max-width: 760px) {
        .when {
            position: static;
            translate: none;
        }
    }
    .empty {
        display: grid;
        justify-items: center;
        gap: 10px;
        padding: 15vh 0;
        text-align: center;
    }
    .empty p {
        max-width: 40ch;
        margin: 0 0 8px;
        color: var(--ink-soft);
    }
</style>
