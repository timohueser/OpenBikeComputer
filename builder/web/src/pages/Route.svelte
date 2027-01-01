<script lang="ts">
    import { untrack } from 'svelte';
    import AnswerKey, { Answer } from '../lib/ui/AnswerKey.svelte';
    import Card from '../lib/ui/Card.svelte';
    import Icon from '../lib/ui/Icon.svelte';
    import Window from '../lib/ui/Window.svelte';
    import Detail from '../components/route/Detail.svelte';
    import Menu from '../lib/ui/Menu.svelte';
    import Facts from '../components/route/Facts.svelte';
    import Picture from '../components/route/Picture.svelte';
    import Rows from '../components/route/Rows.svelte';
    import Share from '../components/route/Share.svelte';
    import { download, routeCourse } from '../components/route/download';
    import { initCore } from '../lib/core/bridge';
    import { writeFitCourse } from '../lib/core/fit';
    import { writeGpx, type GpxImport } from '../lib/core/gpx';
    import type { RouteRecord, SentRoute } from '../lib/library/records';
    import type { Library } from '../lib/library/store';
    import { lineCoordinates } from '../lib/library/summary';
    import { hasEndpoints, planTitle, planView } from '../lib/planner/editor';
    import { downloadPlan, isPlan, newPlan } from '../lib/planner/library';
    import type { RoutePlace } from '../lib/planner/place-index';
    import { routeFacts, routePins, selectedClimb } from '../lib/planner/route-facts';
    import { ridingProfiles } from '../lib/planner/riding-profiles';
    import { LegCache } from '../lib/planner/route-legs';
    import { calculateLine, routingKey, type RoutingLine } from '../lib/planner/routing';
    import { router } from '../lib/router.svelte';
    import { ROUTES } from '../lib/routes';
    import { canRide, rideIndoors } from '../lib/trailview/ride/indoor';
    import { deleted } from './routes/fresh.svelte';
    import { deviceState, stateText, waitingWith } from './routes/state';

    let { library }: { library: Library; active: boolean } = $props();

    const id = $derived(router.id ?? '');
    const legs = new LegCache();
    // Raw: `planView` freezes the trip that it reads.
    let record = $state.raw<RouteRecord | null>();
    let waiting = $state.raw<string[]>(), sent = $state.raw<Record<string, SentRoute>>();
    /** The planner has a draft of the route. The page shows the stored route. */
    let drafted = $state(false);
    let routed = $state.raw<{ key: string; line?: RoutingLine; error?: string }>();
    /** The pointer, as a share of the summary line from 0 to 1. */
    let share = $state<number>();
    let deleting = $state(false), sharing = $state(false), failure = $state('');
    /** The selected part, the stretch of the climb under the pointer and the chosen day, as shares of the line. A chosen
     * day acts as the part when none is selected. */
    let part = $state<[number, number] | null>(null), hover = $state<[number, number] | null>(null);
    let day = $state<[number, number] | null>(null);
    /** The places of the kind chosen in the rows, the ids of the lit places, and the id of the place whose popup is open. */
    let routePlaces = $state.raw<RoutePlace[]>([]), litPlaces = $state.raw<string[]>([]), openPlaceId = $state<string | null>(null);

    const plan = $derived(record && isPlan(record) ? record : undefined);
    // Derived, so the remembered device of a first connection shows at once.
    const device = $derived(record ? deviceState(record, waiting, sent) : undefined);
    const summary = $derived(record?.summary ?? null);
    const name = $derived(plan ? plan.name || planTitle(plan.trip) : record?.name ?? '');
    const key = $derived(plan && hasEndpoints(plan.trip) ? routingKey(plan.trip) : undefined);
    const line = $derived(routed?.key === key ? routed?.line : undefined);
    const error = $derived(!key ? 'This route has no start and finish.' : routed?.key === key ? routed?.error : undefined);
    const facts = $derived(plan && line ? routeFacts(plan.trip, line) : undefined);
    const pins = $derived(plan && summary ? routePins(plan.trip, lineCoordinates(summary), line) : []);
    const changed = $derived(!!plan && !!line && (!summary || Math.abs(planView(plan.trip, line).summary.distance * 1000 - summary.lengthM) > summary.lengthM / 100));
    const focus = $derived(part ?? day);
    const bike = $derived(summary && ridingProfiles[summary.bike]);
    /** "Send to device" answers in the key, until the route no longer waits for the device. */
    const sending = new Answer();
    $effect(() => { if (device !== 'waiting') untrack(() => sending.stop()); });

    $effect(() => {
        const target = id;
        let revision = 0;
        record = undefined;
        [share, deleting, sharing, failure, part, hover, day] = [undefined, false, false, '', null, null, null];
        [routePlaces, litPlaces, openPlaceId] = [[], [], null];
        const load = async () => {
            const run = ++revision;
            const [item, draft] = await Promise.all([library.item(target), library.draft(target)]);
            if (run !== revision) return;
            record = item && 'id' in item ? item : null;
            drafted = !!draft;
        };
        void load();
        const stop = library.onChange((store, key) => { if (store === 'routes' && key === target) void load(); }, true);
        return () => { revision++; stop(); };
    });

    $effect(() => {
        let revision = 0;
        const load = async () => {
            const run = ++revision;
            const state = await Promise.all([library.state('waiting'), library.state('sent')]);
            if (run === revision) [waiting, sent] = state;
        };
        void load();
        const stop = library.onChange((store, key) => { if (store === 'state' && (key === 'waiting' || key === 'sent')) void load(); }, true);
        return () => { revision++; stop(); };
    });

    $effect(() => {
        const current = key;
        if (!current) return;
        const trip = untrack(() => plan!.trip), abort = new AbortController();
        calculateLine(trip, abort.signal, legs).then(
            found => { if (!abort.signal.aborted) routed = { key: current, line: found }; },
            reason => { if (!abort.signal.aborted) routed = { key: current, error: reason instanceof Error ? reason.message : 'Routing is unavailable.' }; });
        return () => abort.abort();
    });

    /** Runs a library action; its error shows under the title. */
    async function act(work: () => Promise<unknown>) {
        failure = '';
        try { await work(); } catch (reason) { failure = reason instanceof Error ? reason.message : String(reason); }
    }

    const rename = (next: string) => act(() => library.renameRoute(id, next));

    async function send(on: boolean) {
        await act(() => library.changeState('waiting', waitingWith(id, on)));
        if (on && !failure) sending.start();
    }

    function duplicate() {
        return act(async () => {
            const copy = await library.saveRoute({ ...newPlan(plan!.trip, `${name} (copy)`), summary });
            location.hash = `${ROUTES.route}/${copy.id}`;
        });
    }

    /** A route goes at once: the planned tab of Routes, where the delete leads, has the line with its Undo. A route that
     * cannot be read goes after the question, with no Undo. */
    function remove(undoable: boolean) {
        deleting = false;
        const key = id, gone = name;
        return act(async () => {
            const undo = await library.removeRoute(key);
            if (undoable) deleted.entry = { key, name: gone, undo };
            router.replace(ROUTES.routes);
        });
    }

    const course = () => routeCourse(name, line!, facts!.stops);
    /** Saves a file that the core writes from the route as it is at the click. The core loads at the first export. */
    function save(type: string, extension: string, write: (route: GpxImport, seconds: number) => BlobPart) {
        const route = course(), seconds = summary?.seconds ?? 0;
        return act(async () => {
            await initCore().catch((cause: unknown) => {
                console.info('Builder core:', cause);
                throw new Error('The export did not load. Check the connection, then export again.', { cause });
            });
            download(write(route, seconds), type, route.name, extension);
        });
    }

    const shareOrExport = $derived([
        { label: 'Share', disabled: !summary, run: () => { sharing = true; } },
        { label: 'Export GPX track', rule: true, disabled: !facts, run: () => void save('application/gpx+xml', 'gpx', writeGpx) },
        // The stored time is at the pace of the route.
        { label: 'Export FIT course', disabled: !facts, run: () => void save('application/vnd.ant.fit', 'fit', (route, elapsedS) => writeFitCourse({ ...route, elapsedS }) as Uint8Array<ArrayBuffer>) },
        { label: 'Download editable plan', run: () => downloadPlan(plan!) },
    ]);
    const more = $derived(plan ? [
        { label: 'Duplicate', run: () => void duplicate() },
        ...canRide() && plan.trip.bike !== 'hiking' ? [{ label: 'Ride indoors', note: 'On a trainer, in TrailView', disabled: !key, run: () => void act(() => rideIndoors(plan)) }] : [],
        { label: 'Delete', rule: true, danger: true, run: () => void remove(true) },
    ] : []);
</script>

<Detail message={record === undefined ? 'Loading…' : record === null ? 'This route is not in the library.' : undefined}
    {name} nameLabel="Route name" onrename={rename} {more} {failure}>
    {#snippet tags()}
        {#if summary && summary.days > 1}<span class="plain">{summary.days} days</span>{/if}
        {#if device}<span class="obc-tag">{stateText[device]}</span>{/if}
    {/snippet}
    {#snippet meta()}
        {#if bike}<Icon name={bike.icon} size={16} />{bike.label}{/if}
        {#if drafted}{#if bike}·{/if} This route has unsaved changes in the planner.{/if}
    {/snippet}
    {#snippet buttons()}
        {#if plan}
            <Menu label="Share or export" icon="share" iconOnPhone items={shareOrExport} />
            <!-- While it answers, the key takes no click: the route already waits, so a click would take it back. -->
            <AnswerKey class="obc-key" word={device === 'waiting' ? 'Do not send' : 'Send to device'} answer={stateText.waiting} answering={sending}
                disabled={device === 'sent'} onclick={() => { if (!sending.on) send(device !== 'waiting'); }} />
            <a class="obc-key obc-amber" href={`${ROUTES.planner}/${id}`}>Open in planner</a>
        {/if}
    {/snippet}
    {#snippet left()}
        {#if plan}
            <Facts {summary} {day} trip={plan.trip} {line} {facts} {error} {changed} {part}
                onpart={next => part = next} bind:hover />
        {:else}
            <Card>
                <p class="unread">This route cannot be read.</p>
                <button type="button" class="obc-key obc-danger" onclick={() => deleting = true}>Delete</button>
            </Card>
        {/if}
    {/snippet}
    {#snippet picture()}
        {#if summary}<Picture {library} {id} {summary} {pins} mark={share} onpoint={next => share = next ?? undefined}
            part={focus} lit={hover ?? focus} peak={selectedClimb(facts, part)?.steepest?.stretch} {routePlaces} bind:litPlaces bind:openPlaceId />{/if}
    {/snippet}
    {#if plan && summary}
        {#key id}<Rows {summary} trip={plan.trip} {line} failed={!!error} {facts} {pins} mark={share} onpoint={next => share = next ?? undefined}
            {part} onpart={next => part = next} bind:hover onday={next => day = next}
            bind:routePlaces bind:litPlaces bind:openPlaceId />{/key}
    {/if}
    {#if sharing && summary}<Share {library} {id} {name} {summary} onClose={() => sharing = false} />{/if}
    {#if deleting}
        <Window title="Delete this route?" onClose={() => deleting = false}>
            <p>“{name}” goes. You cannot undo this.</p>
            <div class="window-buttons">
                <button type="button" class="obc-key obc-quiet" onclick={() => deleting = false}>Cancel</button>
                <button type="button" class="obc-key obc-danger" onclick={() => remove(false)}>Delete</button>
            </div>
        </Window>
    {/if}
</Detail>

<style>
    .unread {
        margin: 0 0 12px;
    }
</style>
