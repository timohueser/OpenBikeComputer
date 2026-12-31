<!-- The Routes page: the planned routes or the rides in a list with a search and filters, on a map, and the selected one
     in a card. What the rider added from files is on top of the list, with the tag "New". A third tab has the rides on the trainer. -->
<script lang="ts">
    import { onMount, tick, untrack } from 'svelte';
    import Icon from '../lib/ui/Icon.svelte';
    import Switch from '../lib/ui/Switch.svelte';
    import Tabs from '../lib/ui/Tabs.svelte';
    import Cover from '../lib/covers/Cover.svelte';
    import { initCore } from '../lib/core/bridge';
    import { keepInHistory } from '../lib/keep-in-history.svelte';
    import { unfold } from '../lib/ui/motion';
    import { groups } from '../lib/library/groups';
    import type { Bike, LibraryState, RideRecord, RouteListing } from '../lib/library/records';
    import { yearTotals } from '../lib/library/statistics';
    import type { Library } from '../lib/library/store';
    import { trips } from '../lib/library/trips';
    import { activityWords, ridingProfiles } from '../lib/planner/riding-profiles';
    import { router } from '../lib/router.svelte';
    import { INDOOR, RECORDED, ROUTES } from '../lib/routes';
    import { distanceIn, formatDistance, formatHeight, heightIn } from '../lib/settings/format';
    import { canRide, indoor } from '../lib/trailview/ride/indoor';
    import Chips from './routes/Chips.svelte';
    import IndoorTab from './routes/IndoorTab.svelte';
    import ListAndMap from './routes/ListAndMap.svelte';
    import RouteRow from './routes/RouteRow.svelte';
    import { readSearch, results, rideItem, routeItem, type Box, type Chips as ChipValues, type Item, type RideItem } from './routes/filter';
    import { deleted as handed, fresh, newFirst } from './routes/fresh.svelte';
    import { dayText, rideRows, rowBike, tripDates, type Row } from './routes/rows';
    import SelectedCard from './routes/SelectedCard.svelte';
    import Statistics from './routes/Statistics.svelte';
    import WindowedList from './routes/WindowedList.svelte';
    import { deviceState, type DeviceState } from './routes/state';
    import type { Place } from './routes/window';

    let { library }: { library: Library; active: boolean } = $props();

    /** A page that sends the rider here can give the search to start with. */
    const search = () => history.state?.search as { chips?: ChipValues; text?: string; place?: Place } | undefined;
    const READ_AFTER_MS = 200;
    const BADGES: Record<DeviceState, string> = { waiting: 'Waits', sent: 'On the device', changed: 'Changed' };
    const KEYS = { planned: ['bike', 'place', 'length', 'climb', 'days'], ridden: ['place', 'year', 'bike', 'length'] } as const;
    const TABS = { planned: ROUTES.routes, recorded: RECORDED, indoor: INDOOR };
    const tabOf = (id: string | undefined): keyof typeof TABS => id === 'recorded' || id === 'indoor' ? id : 'planned';

    let records = $state.raw<RouteListing[]>(), rides = $state.raw<RideRecord[]>(), rideCount = $state<number>(), indoorCount = $state(0);
    let waiting = $state.raw<LibraryState['waiting']>(), sent = $state.raw<LibraryState['sent']>();
    let failure = $state('');
    let chips = $state<ChipValues>(search()?.chips ?? {}), text = $state(search()?.text ?? '');
    let onlyView = $state(false), view = $state.raw<Box>(), selected = $state<string>(), fit = $state(0), adding = $state(false), statistics = $state(false);
    /** The ride groups by ride key, once `groups` ends; until then each ride is its own group. */
    let grouped = $state.raw(new Map<string, string>()), grouping = $state(false), opened = $state<string>();
    /** The route or the ride that the rider deleted on its page, for the line over the list that puts it back. The next
     * change of the library or of the tab ends the line, and so does leaving the page. */
    let deleted = $state.raw(handed.entry);
    handed.entry = undefined;
    /** The list of the open tab, which draws only the rows near its view: `show` brings a row and gives it. */
    let rowList = $state<{ show: (key: string, top?: number) => Promise<HTMLElement | undefined> }>();
    /** Where the list is, and where the rider left it in this entry of the history. */
    let place = $state.raw<Place>(), start = $state.raw(search()?.place);
    const lineId = $props.id();

    /** The view of the address. The page keeps it while the address goes to another page. */
    let tab = $state(tabOf(router.id));
    const ridden = $derived(tab === 'recorded');
    const routeItems = $derived(records?.map(routeItem) ?? []);
    const rideItems = $derived(rides?.map(rideItem) ?? []);
    const items: Item[] = $derived(ridden ? rideItems : routeItems);
    const shown = $derived(newFirst(results(items, chips, text, onlyView ? view : undefined), item => fresh.has(item.id)));
    /** The value of each item that the text and the other chips keep, for the bars of the slider of `key`. */
    const values = (key: 'length' | 'climb') => results(items, { ...chips, [key]: undefined }, text, onlyView ? view : undefined)
        .flatMap(({ summary }) => summary ? [key === 'length' ? distanceIn(summary.lengthM) : heightIn(summary.climbM)] : []);
    const tripList = $derived(trips(rides ?? []));
    /** A row of rides is new while one of its rides is. */
    const isNew = (row: Row) => row.rides.some(ride => fresh.has(ride.id));
    const rows = $derived(ridden ? newFirst(rideRows(shown as RideItem[], tripList, grouped, new Map(routeItems.map(item => [item.id, item.name]))), isNew) : []);
    const group = $derived(rows.find(row => row.kind === 'group' && row.id === opened));
    let cardCredits = $state<string[]>([]);
    /** The rows of the list: the routes, the ride rows, or the rides of the open group. */
    const listRows: Row[] = $derived(group ? group.rides.map(ride => ({ kind: 'ride', id: ride.id, name: ride.name, rides: [ride], at: ride.at }))
        : ridden ? rows : []);
    const mapShown = $derived(ridden ? listRows.flatMap(row => row.rides) : shown);
    const rowKey = (row: Row) => `${row.kind}:${row.id}`;
    const chosenRow = $derived(listRows.find(row => rowKey(row) === selected));
    const chosen = $derived(ridden ? chosenRow?.rides[0] : shown.find(item => item.id === selected));
    const states = $derived(new Map(records?.map(record => [record.id, deviceState(record, waiting, sent)])));
    const times = $derived([...grouped.values()].reduce((counts, id) => counts.set(id, (counts.get(id) ?? 0) + 1), new Map<string, number>()));
    const count = (n: number, one: string) => `${n.toLocaleString('en')} ${one}${n === 1 ? '' : 's'}`;
    const noun = $derived(ridden ? 'track' : 'route');
    const listed = $derived((ridden ? rides : records) !== undefined);
    const years = $derived([...new Set(rideItems.map(item => new Date(item.at).getFullYear()))].sort((a, b) => b - a));
    const year = $derived(chips.year ?? new Date().getFullYear());
    const totals = $derived(yearTotals(rides ?? [], year));
    /** The year by bike, and on foot after it when the year has hikes. A year with no ride shows by bike. */
    const yearText = $derived([...totals.bike.count || !totals.foot.count ? [formatDistance(totals.bike.lengthM), count(totals.bike.count, activityWords.bike.one)] : [],
        ...totals.foot.count ? [formatDistance(totals.foot.lengthM), count(totals.foot.count, activityWords.foot.one)] : []]);

    // The map fits the results when the list first shows, after a chip change and in the other view, unless it keeps its
    // view. A reload of the library after a write does not move it.
    $effect(() => {
        void JSON.stringify(chips);
        void opened;
        if (listed && !untrack(() => onlyView)) untrack(() => fit++);
    });

    // A chip, a deleted first ride or a new route of the group can end the open group.
    $effect(() => {
        if (opened && !group) opened = undefined;
    });

    // Each view has its own entry of the history, with its own search.
    $effect(() => {
        const next = tabOf(router.id);
        if (router.route !== 'routes' || next === untrack(() => tab)) return;
        reading?.abort();
        tab = next;
        untrack(() => { [chips, text, place, start, selected, opened, deleted] = [search()?.chips ?? {}, search()?.text ?? '', undefined, search()?.place, undefined, undefined, undefined]; });
    });

    // Back from another page brings the search and the place of the list again.
    const keep = keepInHistory('search', () => ({ chips, text, place }));

    const failed = (reason: unknown) => { failure = reason instanceof Error ? reason.message : String(reason); };
    // Only the recorded list and the run count on a selected plan need the tracks.
    const needRides = $derived(rideCount !== undefined && (ridden || (!!chosen?.summary && rideCount > 0)));
    let rideVersion = $state(0), apartVersion = $state(0);
    let readingRides: Promise<void> | undefined;
    $effect(() => {
        if (!needRides) {
            rides = undefined;
            readingRides = undefined;
            return;
        }
        void rideVersion;
        let live = true;
        readingRides = library.rides().then(next => {
            if (live) rides = next;
        }, reason => { if (live) failed(reason); });
        return () => { live = false; };
    });

    // Keep an open group in place while recalculating it. Device state and filters don't affect membership.
    $effect(() => {
        const tracks = rides, plans = records;
        if (!tracks || !plans) {
            grouped = new Map();
            grouping = false;
            return;
        }
        void apartVersion;
        grouping = true;
        const abort = new AbortController();
        library.state('apart').then(apart => groups(tracks, plans, apart, abort.signal)).then(next => {
            if (!abort.signal.aborted) { grouped = next; grouping = false; }
        }, reason => { if (!abort.signal.aborted) failed(reason); });
        return () => abort.abort();
    });
    // Back brings the list to the place where the rider left it, once the list has all its rows, unless the rider
    // scrolled it by then. This effect comes after the one that finds the groups: `grouping` is of the tracks read.
    $effect(() => {
        if (!start || !rowList || (ridden && (!rides || !records || grouping))) return;
        const { key, top } = start;
        start = undefined;
        if (!untrack(() => place)) void rowList.show(key, top);
    });

    let revision = 0, routesChanged = true, ridesChanged = true, apartChanged = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    async function load() {
        clearTimeout(timer);
        const run = ++revision;
        try {
            const [list, count, ids, copies] = await Promise.all([routesChanged ? library.routeList() : undefined,
                ridesChanged ? library.rideCount() : undefined, library.state('waiting'), library.state('sent')]);
            if (run !== revision) return;
            if (list) records = list.routes;
            if (count !== undefined) { rideCount = count; rideVersion++; }
            if (apartChanged) apartVersion++;
            routesChanged = ridesChanged = apartChanged = false;
            [waiting, sent] = [ids, copies];
        } catch (reason) {
            if (run === revision) failed(reason);
        }
    }

    onMount(() => {
        // The key "Delete" went with the page of the ride.
        if (deleted) document.querySelector<HTMLElement>('.list .deleted button')?.focus();
        void load();
        const stop = library.onChange((store, key) => {
            if (store === 'routes') routesChanged = true;
            else if (store === 'rides') ridesChanged = true;
            else if (store === 'state' && key === 'apart') apartChanged = true;
            else if (store !== 'state' || !['waiting', 'sent'].includes(key)) return;
            revision++;
            const had = !restoring && document.activeElement?.closest('.deleted');
            deleted = undefined;
            if (had) focusList();
            clearTimeout(timer);
            timer = setTimeout(load, READ_AFTER_MS);
        }, true);
        return () => { revision++; stop(); clearTimeout(timer); reading?.abort(); };
    });
    onMount(() => {
        const count = () => void indoor.rideCount().then(next => indoorCount = next, () => {});
        count();
        return indoor.onChange(store => { if (store === 'rides') count(); }, true);
    });

    /** Enter turns a place that the text names into a chip. */
    let reading: AbortController | undefined;
    /** Only the answer for the text that is still in the field changes the search; a failure keeps the text. */
    async function understand() {
        reading?.abort();
        const current = reading = new AbortController(), sent = text;
        failure = '';
        try {
            const read = await readSearch(sent, view ?? [-180, -85, 180, 85], AbortSignal.any([current.signal, AbortSignal.timeout(10_000)]));
            if (!current.signal.aborted && text === sent) [chips, text] = [{ ...chips, ...read.chips }, read.rest];
        } catch (reason) {
            if (!current.signal.aborted) failure = reason instanceof Error ? reason.message : String(reason);
        }
    }

    /** The row of the ridden view that holds a ride. */
    const rowOf = (id: string | undefined) => ridden ? listRows.find(row => row.rides.some(ride => ride.id === id)) : undefined;

    /** The focus that "Undo" had goes to `row`, else to the search field, else to the open tab when the list is empty. */
    const focusList = (row?: HTMLElement | null) => (row ?? document.querySelector<HTMLElement>('.list input[type="search"]')
        ?? document.querySelector<HTMLElement>('[role="tab"][aria-selected="true"]'))?.focus();

    /** While an Undo puts its entry back, the change that it makes leaves the focus to the Undo. */
    let restoring = false;
    /** Puts the deleted route or ride back. Its row takes the focus from "Undo", which goes with the line. */
    async function undo({ key, undo }: { key: string; undo: () => Promise<void> }) {
        failure = '';
        restoring = true;
        try {
            await undo();
            await load();
            await tick();
            await readingRides;
        } catch (reason) {
            failure = reason instanceof Error ? reason.message : String(reason);
            return;
        } finally {
            restoring = false;
        }
        await tick();
        const row = rowOf(key), shownKey = ridden ? row && rowKey(row) : key;
        focusList(shownKey ? (await rowList?.show(shownKey))?.querySelector<HTMLElement>('.row') : null);
    }

    /** A click on a line selects its route, or the row that holds the ride. */
    function select(id: string | undefined) {
        const row = rowOf(id);
        selected = row ? rowKey(row) : ridden ? undefined : id;
    }

    /** The row of a trip is in the list only with no search and no open group. The list then scrolls to the row. */
    function showTrip(id: string) {
        [chips, text, onlyView, opened, selected] = [{}, '', false, undefined, `trip:${id}`];
        void rowList?.show(selected);
    }

    /** The figures, the tags, the date of a ride row, and the room of the button that opens a group. */
    function rideLine(row: Row) {
        const first = row.rides[0];
        if (row.kind === 'trip') return { figures: [{ text: formatDistance(row.rides.reduce((sum, ride) => sum + ride.summary.lengthM, 0)) }], tags: [count(row.days!, 'day')], date: tripDates(row) };
        if (row.kind === 'group') return { figures: [{ text: formatDistance(first.summary.lengthM) }], date: `last on ${dayText(first.at)}`, room: `${count(row.rides.length, 'track')} ›` };
        return { figures: [{ text: formatDistance(first.summary.lengthM) }, { text: formatHeight(first.summary.climbM), climb: true }], date: dayText(first.at) };
    }

    const bike = (value: Bike | undefined) => value && { icon: ridingProfiles[value].icon, activity: ridingProfiles[value].label };

    const addFiles = () => initCore().then(() => import('./AddFiles.svelte')).then(module => module.default);
</script>

<!-- Escape in an open window or menu closes only the window or the menu. -->
<svelte:window onkeydown={event => { if (event.key === 'Escape' && !event.defaultPrevented && !document.querySelector('dialog[open]')) selected = undefined; }} />

{#snippet tabs()}
    <!-- With no ride yet, the tab shows only where the rider can ride. -->
    <Tabs title label="Planned, recorded or indoor" value={tab}
        options={[{ value: 'planned', label: 'Planned', count: records?.length }, { value: 'recorded', label: 'Recorded', count: rides?.length ?? rideCount },
            ...canRide() || indoorCount || tab === 'indoor' ? [{ value: 'indoor' as const, label: 'Indoor', count: indoorCount }] : []]}
        onChange={next => { keep(); location.hash = TABS[next]; }} />
{/snippet}

{#if tab === 'indoor'}
<IndoorTab {library} {tabs} {deleted} />
{:else}
<!-- A route or a ride that the chips hide is not drawn as selected. -->
<ListAndMap title="Routes" {tabs} {failure} {items} shown={mapShown} {fit} look={ridden ? 'ride' : 'route'} credits={chosen ? cardCredits : []}
    selected={ridden ? chosenRow?.rides.map(ride => ride.id) ?? [] : chosen ? [chosen.id] : []} together={id => rowOf(id)?.rides.map(ride => ride.id) ?? [id]} onselect={select} onview={next => view = next}
    card={chosen ? selectedCard : undefined}>
    {#snippet actions(small: boolean)}
        <button type="button" class="obc-key" class:obc-small={small} onclick={() => adding = true}><Icon name="upload" size={small ? 15 : 18} />Add files</button>
        {#if !ridden}<a class="obc-key obc-amber" class:obc-small={small} href={`${ROUTES.planner}/new`}><Icon name="plus" size={small ? 15 : 18} />New route</a>{/if}
    {/snippet}
    {#snippet list()}
        {#if deleted}
            {@const gone = deleted}
            <!-- A status that comes filled may go unspoken, so "Undo" carries its text too. -->
            <p class="obc-line deleted" role="status" transition:unfold><span id={lineId}>{gone.name} was deleted.</span><button type="button" aria-describedby={lineId} onclick={() => undo(gone)}>Undo</button></p>
        {/if}
        {#if !listed}
            <p class="note">Loading…</p>
        {:else if !items.length}
            <p class="note empty">
                <strong>{ridden ? 'Nothing recorded yet.' : 'No routes yet.'}</strong>
                {ridden ? 'Connect the device, or add GPX and FIT files.' : 'Plan one, or add GPX and FIT files.'}
            </p>
        {:else}
            <label class="obc-field">
                <Icon name="search" size={18} />
                <input type="search" aria-label={ridden ? 'Search your tracks' : 'Search your routes'}
                    placeholder={ridden ? 'Search your tracks, or a place' : 'Search your routes, or a place'}
                    bind:value={text} onkeydown={event => { if (event.key === 'Enter' && text.trim()) void understand(); }} />
            </label>
            <!-- Each view has its own filters, so its menus start closed. -->
            {#key ridden}<Chips bind:chips {view} keys={[...KEYS[ridden ? 'ridden' : 'planned']]} {years} {values} />{/key}
            {#if group}
                <p class="group">
                    <button type="button" class="obc-key obc-small obc-quiet" onclick={() => { opened = undefined; selected = undefined; }}>‹ All tracks</button>
                    · {group.name} · {count(group.rides.length, 'track')}
                </p>
            {/if}
            {#if ridden}
                <WindowedList bind:this={rowList} bind:place rows={listRows} keyOf={rowKey} current={selected} empty="No track matches. Remove a chip or change the text.">
                    {#snippet row(row: Row)}
                        {@const first = row.rides[0]}
                        {@const key = rowKey(row)}
                        <RouteRow name={row.name} {...bike(rowBike(row))} current={key === selected} line={first.id} fresh={isNew(row)}
                            onclick={() => selected = key} {...rideLine(row)}>
                            {#snippet picture()}<Cover {library} id={first.id} />{/snippet}
                        </RouteRow>
                        {#if row.kind === 'group'}
                            <button type="button" class="open" onclick={() => { opened = row.id; selected = undefined; }}>{count(row.rides.length, 'track')} ›</button>
                        {/if}
                    {/snippet}
                </WindowedList>
            {:else}
                <WindowedList bind:this={rowList} bind:place rows={shown} keyOf={item => item.id} current={selected} empty="No route matches. Remove a chip or change the text.">
                    {#snippet row(item: Item)}
                        {@const state = states.get(item.id)}
                        {@const summary = item.kind === 'route' && item.summary}
                        <RouteRow name={item.name} {...bike(item.summary?.bike)} current={item.id === selected} line={item.id} fresh={fresh.has(item.id)}
                            onclick={() => selected = item.id}
                            figures={summary ? [{ text: formatDistance(summary.lengthM) }, { text: formatHeight(summary.climbM), climb: true }] : undefined}
                            tags={summary && summary.days > 1 ? [`${summary.days} days`] : []} date={dayText(item.at)}
                            badge={state && { text: BADGES[state], kind: state }}>
                            {#snippet picture()}{#if item.summary}<Cover {library} id={item.id} />{/if}{/snippet}
                        </RouteRow>
                    {/snippet}
                </WindowedList>
            {/if}
            <div class="foot">
                <span>{shown.length === items.length ? count(items.length, noun) : `${shown.length.toLocaleString('en')} of ${count(items.length, noun)}`}</span>
                <span class="switch"><Switch bind:checked={onlyView} label="Only in this map view" /></span>
            </div>
            {#if ridden}
                <button type="button" class="totals" aria-haspopup="dialog" onclick={() => statistics = true}>
                    <span class="meta"><strong>{year}</strong>{#each yearText as part, i (i)}{' · '}<span>{part}</span>{/each}</span>
                    <span aria-hidden="true">›</span>
                </button>
            {/if}
        {/if}
    {/snippet}
</ListAndMap>
{/if}

{#snippet selectedCard(refocus: () => void)}
    <SelectedCard {library} item={chosen!} row={chosenRow} device={states.get(chosen!.id)} inGroup={!!group} bind:credits={cardCredits}
        runs={!ridden && !grouping ? times.get(chosen!.id) : undefined}
        route={chosenRow?.kind === 'group' && records?.some(record => record.id === chosenRow.id) ? chosenRow.id : undefined}
        onclose={() => { refocus(); selected = undefined; }} />
{/snippet}

{#if statistics}
    <Statistics rides={rides ?? []} trips={tripList} onClose={() => statistics = false} onTrip={showTrip} />
{/if}

{#if adding}
    {#await addFiles() then AddFiles}
        <AddFiles {library} onClose={() => adding = false} />
    {:catch error}
        <p class="failure" role="alert">{error instanceof Error ? error.message : String(error)}</p>
    {/await}
{/if}

<style>
    .failure {
        margin: 0;
        color: var(--coral);
    }
    .note {
        margin: 4px 0;
        color: var(--ink-soft);
    }
    .empty {
        max-width: 26ch;
        margin: auto;
        padding: 24px 0;
        text-align: center;
    }
    .empty strong {
        display: block;
        margin-bottom: 4px;
        color: var(--ink);
        font-size: 16px;
    }
    .obc-field {
        flex: none;
    }
    .deleted {
        flex: none;
        margin-bottom: 12px;
    }
    .group {
        display: flex;
        align-items: center;
        gap: 4px;
        margin: 0 0 6px;
        color: var(--ink-soft);
        font-size: 13px;
    }
    .group .obc-key {
        margin-left: -6px;
        color: var(--ink);
    }
    /* The button that opens a group lies on its row, over a column of the row with the same text, padding and font size. */
    .open {
        position: absolute;
        top: 10px;
        right: 10px;
        padding: 2px 4px;
        border: 0;
        border-radius: 3px;
        background: none;
        color: var(--ink-soft);
        font-size: 13px;
        white-space: nowrap;
        transition: background-color var(--tint) var(--arrive);
    }
    .open:hover {
        background: var(--tan-2);
    }
    .foot {
        display: flex;
        flex: none;
        align-items: center;
        gap: 10px;
        padding-top: 12px;
        border-top: 1px solid var(--line);
        font-size: 14px;
    }
    .switch {
        margin-left: auto;
    }
    /* The year under the foot is the row that opens the statistics. */
    .totals {
        display: flex;
        flex: none;
        align-items: center;
        justify-content: space-between;
        gap: 12px;
        margin: 6px -10px -6px;
        padding: 6px 10px;
        border: 0;
        border-radius: 3px;
        background: none;
        color: var(--ink-soft);
        text-align: left;
        transition: background-color var(--tint) var(--arrive);
    }
    .totals:hover {
        background: var(--tan-1);
    }
    .totals .meta {
        font-size: 13px;
    }
    .totals .meta span {
        white-space: nowrap;
    }
    .totals strong {
        color: var(--ink);
    }
</style>
