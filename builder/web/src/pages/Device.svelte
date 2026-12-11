<script lang="ts">
    import { onMount } from 'svelte';
    import Card from '../lib/ui/Card.svelte';
    import Window from '../lib/ui/Window.svelte';
    import Icon from '../lib/ui/Icon.svelte';
    import Drawing from './device/Drawing.svelte';
    import Software from './device/Software.svelte';
    import { deviceHolder } from '../lib/device/session.svelte';
    import { deviceName, rememberDevice, remembered, rememberedReady } from '../lib/device-sync/remembered.svelte';
    import { deviceSync, type MapStep } from '../lib/device-sync/state.svelte';
    import { formatBytes } from '../lib/format';
    import { updateStatus } from '../lib/firmware/release';
    import { allOnCard, type NextMap, type RouteRecord } from '../lib/library/records';
    import type { Library } from '../lib/library/store';
    import { planTitle } from '../lib/planner/editor';
    import { isPlan } from '../lib/planner/library';
    import { platform } from '../lib/platform';
    import { ROUTES } from '../lib/routes';
    import type { FlatStoreClient } from '../lib/usb/client';
    import { deviceArea, sameArea } from '../lib/device-sync/area';

    let { library }: { library: Library; active: boolean } = $props();

    type Named = { id: string; name: string };
    const siteBase = import.meta.env.VITE_SITE_BASE || '/';
    /** What the library holds for the remembered device: the routes that wait or leave, the routes on its card with the
     * number of their route objects, the rides that came from its card, and the map that waits. */
    let held = $state.raw<{ waiting: Named[]; leaving: number; sent: Named[]; objects: number; rides: number; last: number | null; next: NextMap | null }>(
        { waiting: [], leaving: 0, sent: [], objects: 0, rides: 0, last: null, next: null });
    /** The regions of the map catalog, loaded one time when a map waits: a region of it can be the map on the device. */
    let regions = $state.raw<{ id: string; name: string }[] | null>(null);
    let asked = false;
    let reads = 0;
    /** The rider clicked Disconnect, and the device did not connect again since. */
    let released = $state(false);
    /** The software row uses the client; a sync now would fail with `busy`. */
    let updating = $state(false);
    let softwareNotice = $state<{ serial: string; version: string; text: string } | null>(null);
    function reportSoftware(serial: string) {
        return (version: string, text: string | null) => { softwareNotice = text ? { serial, version, text } : null; };
    }
    /** The question before a map download in a browser that saves data. */
    let asking = $state(false);
    /** The question before a format, with the device and the card that it is about: the format goes to no other. */
    let erasing = $state.raw<{ client: FlatStoreClient; serial: string; storeId: string | null } | null>(null);
    /** A format runs, or it ended and the device did not restart yet. */
    let formatting = $state(false);
    let formatProblem = $state('');

    const session = $derived(deviceHolder.session);
    const status = $derived(session?.status);
    const device = $derived(remembered.device);
    const raw = $derived(deviceHolder.error ?? (status === 'error' ? session?.error : null));
    // Chrome names `claimInterface` when another page holds the device.
    const error = $derived(raw && /claim/i.test(raw) ? 'Another tab uses the device. Close it, then connect again.' : raw);
    const view = $derived(
        status === 'unsupported' ? 'cannot'
            : !session && !deviceHolder.error ? 'loading'
            : rememberedReady() ? 'connected'
            : device ? 'before' : 'never');
    /** A device on the cable that is not the remembered one; Connect uses it with no chooser. */
    const other = $derived(view !== 'connected' && status === 'ready' && session?.info ? { name: deviceName(session.info.serialNumber), formatted: !!session.store } : null);
    $effect(() => { if (status === 'ready') released = false; });
    $effect(() => {
        const info = session?.info;
        if (!softwareNotice || !info || info.serialNumber !== softwareNotice.serial) return;
        const installed = updateStatus(info.firmwareRevision, softwareNotice.version);
        if (installed === 'current' || installed === 'ahead') softwareNotice = null;
    });
    // The link went: the format ended, and a sentence about it is of a card that the page cannot see any more.
    $effect(() => { if (status !== 'ready') { formatting = false; formatProblem = ''; } });
    const busy = $derived(deviceSync.running || updating || !!deviceSync.map || formatting);
    // The question closes when its device or its card is not on the cable any more.
    $effect(() => {
        if (erasing && (session?.client !== erasing.client || session.info?.serialNumber !== erasing.serial || (session.store?.storeId ?? null) !== erasing.storeId)) erasing = null;
    });

    const plural = (count: number, word: string) => `${count} ${word}${count === 1 ? '' : 's'}`;
    const day = (date: Date) => date.toLocaleDateString('en-GB', { day: 'numeric', month: 'long' });
    function lastSync(at: number | null): string {
        if (at === null) return 'No sync yet';
        const date = new Date(at);
        return date.toDateString() === new Date().toDateString()
            ? `Last sync today at ${date.toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' })}`
            : `Last sync on ${day(date)}`;
    }
    const report = $derived(deviceSync.report);
    const did = $derived(report ? [
        report.rides && `${plural(report.rides, 'track')} came in`,
        report.sent && `${plural(report.sent, 'route')} sent`,
        report.trips && `${plural(report.trips, 'trip')} sent`,
        report.removed && `${plural(report.removed, 'route')} removed`,
        report.removedTrips && `${plural(report.removedTrips, 'trip')} removed`,
    ].filter(Boolean).join(' · ') : '');
    const more = $derived(device ? device.routes - held.objects : 0);
    const parts = $derived(device ? [
        { label: 'Map', bytes: device.bytes.map, colour: 'var(--water)' },
        { label: 'Routes', bytes: device.bytes.routes, colour: 'var(--route)' },
        { label: 'Tracks', bytes: device.bytes.rides, colour: 'var(--rust)' },
    ] : []);
    const storage = $derived(session?.store?.storeId === device?.storeId ? device?.storage : null);
    const otherUsed = $derived(storage ? Math.max(0,
        storage.totalBytes - storage.freeBytes - parts.reduce((sum, part) => sum + part.bytes, 0)) : 0);

    const nameOf = (route: RouteRecord) => route.name || (isPlan(route) ? planTitle(route.trip) : 'Route');
    async function named(ids: string[]): Promise<Named[]> {
        const routes = await Promise.all(ids.map(id => library.item(id)));
        return routes.flatMap(route => route && 'id' in route ? [{ id: route.id, name: nameOf(route) }] : []);
    }

    /** The rides come from `library.rides()`: a ride record names its card in `device`, and the library has no index of it. */
    async function read(card: string | undefined) {
        const mine = ++reads;
        const [waiting, leaving, sent, next, rides] = await Promise.all([library.state('waiting'), library.state('leaving'), library.state('sent'),
            library.state('nextMap'), card ? library.rides() : []]);
        const onCard = Object.entries(sent ?? {}).filter(([, copy]) => allOnCard(copy, card));
        const fromCard = rides.filter(ride => ride.device?.startsWith(`${card}:`));
        const now = { waiting: await named(waiting ?? []), leaving: leaving?.length ?? 0, sent: await named(onCard.map(([id]) => id)),
            objects: onCard.reduce((count, [, copy]) => count + copy.days.filter(day => day && !copy.gone.includes(day)).length, 0),
            rides: fromCard.length, last: fromCard.length ? Math.max(...fromCard.map(ride => ride.summary.start)) : null, next: next ?? null };
        if (mine === reads) held = now;
    }

    onMount(() => {
        void deviceHolder.open();
        return library.onChange(store => { if (store === 'state' || store === 'rides' || store === 'routes') void read(remembered.device?.storeId); });
    });
    $effect(() => { void read(device?.storeId); });

    $effect(() => {
        if (!held.next || asked) return;
        asked = true;
        void platform.catalog().then(({ body }) => (JSON.parse(body).regions as { id: string; name: string }[]).map(({ id, name }) => ({ id, name })), () => [])
            .then(list => { regions = list; });
    });
    /** What the map that waits changes against the map on the device; null until the regions are there. */
    const news = $derived.by(() => {
        if (!held.next || !regions) return null;
        const known = deviceArea(device, regions);
        return known && sameArea(held.next, known) ? 'New colours' : 'New area';
    });

    const stepText = (step: MapStep) => step.phase === 'wait' ? 'Waits for another map build'
        : step.phase === 'build' ? 'Build' : `${step.phase === 'download' ? 'Download' : 'Send'} ${step.percent}\u00a0%`;

    function sendMap() {
        if ((navigator as Navigator & { connection?: { saveData?: boolean } }).connection?.saveData) asking = true;
        else deviceSync.sendMap();
    }

    /** A device that this page adopted is remembered as it is: a second chooser would open a second link to it. */
    function connect() {
        const current = session;
        if (!current) return;
        const adopted = current.status === 'ready' ? Promise.resolve(true) : current.requestDevice();
        void adopted.then(ok => {
            if (ok && current.status === 'ready' && current.info && current.store) rememberDevice(current.info, current.store);
        });
    }

    function release() {
        released = true;
        void session?.disconnect();
    }

    function askFormat() {
        const client = session?.client, serial = session?.info?.serialNumber;
        if (client && serial && !busy) erasing = { client, serial, storeId: session.store?.storeId ?? null };
    }

    /** Erases the card of the question. The device restarts after its answer, so `formatting` ends when the link goes. */
    async function format() {
        const target = erasing;
        if (!target || busy) return;
        erasing = null;
        formatting = true;
        formatProblem = '';
        try {
            await target.client.format(target.storeId);
        } catch (cause) {
            // After the link went, the card can have its format in spite of the lost answer.
            if (session?.client !== target.client) return;
            formatProblem = `The format did not work: ${cause instanceof Error ? cause.message : String(cause)}`;
            formatting = false;
        }
    }
</script>

{#snippet connectButton(label: string)}
    {#if other && !other.formatted}
        <button type="button" class="obc-key obc-amber" onclick={askFormat} disabled={busy}>{formatting ? 'Formatting' : 'Format'}</button>
    {:else}
        <button type="button" class="obc-key obc-amber" onclick={connect} disabled={status === 'connecting'}>
            <Icon name="plug" />{status === 'connecting' ? 'Connecting' : other ? `Use ${other.name}` : label}
        </button>
    {/if}
{/snippet}

<!-- The map on the device, the map that waits for it, or the send of that map. A click on "Send the map" is the only
     start of a map build. -->
{#snippet mapRow(connected: boolean)}
    {@const step = connected ? deviceSync.map : null}
    {@const failed = deviceSync.mapProblem}
    <div class="row">
        <span class="label">Map</span>
        <div>
            {#if step}
                {@const share = step.phase === 'download' || step.phase === 'send' ? step.percent : 0}
                <p class="syncing"><span class="turning"><Icon name="sync" size={16} /></span>{stepText(step)}</p>
                <div class="progress" role="progressbar" aria-label="The send of the map" aria-valuemin={0} aria-valuemax={100} aria-valuenow={share}>
                    <span style:width={`${share}%`}></span>
                </div>
            {:else}
                {#if held.next}
                    {#if news}<p>{news} · {formatBytes(held.next.bytes)}</p>{/if}
                    {#if failed}<p class="second" class:problem={!failed.stopped} role={failed.stopped ? undefined : 'alert'}>{failed.text}</p>{/if}
                {:else if device?.at != null}
                    <p>{device.map ?? 'No map'}</p>
                {/if}
                <p class="second"><a href={ROUTES.area}>Change the area of the map</a></p>
            {/if}
        </div>
        {#if step}
            <div><button type="button" class="obc-key obc-small map" onclick={() => deviceSync.stop()} disabled={step.storing}>Stop</button></div>
        {:else if held.next && connected}
            <div><button type="button" class="obc-key obc-small map" onclick={sendMap} disabled={busy}>Send the map</button></div>
        {/if}
    </div>
{/snippet}

{#snippet links(routes: Named[])}
    {#each routes as route, i (route.id)}{#if i}{' · '}{/if}<a href={`${ROUTES.route}/${route.id}`}>{route.name}</a>{/each}
{/snippet}

<!-- With no remembered device the page loads into the intro, so the loading view has its layout. -->
<main class:intro={view === 'never' || view === 'cannot' || (view === 'loading' && !device)}>
    <div class="stage">{#key view === 'connected'}<Drawing live={view === 'connected'} />{/key}</div>
    {#if (view === 'connected' || view === 'before') && device}
        {@const connected = view === 'connected'}
        <div class="side known">
            <header>
                <h1>{deviceName(device.serial)}</h1>
                <span class="state"><span class="dot" class:on={connected}></span>{connected ? 'Connected' : released ? 'Disconnected' : 'Not connected'}</span>
                <span class="actions">
                    {#if connected}
                        <button type="button" class="obc-key" onclick={release} disabled={busy}>Disconnect</button>
                    {:else}
                        {@render connectButton('Connect')}
                    {/if}
                </span>
            </header>
            {#if !connected && (other || error)}
                {@const problem = error ?? (other && !other.formatted ? formatProblem : '')}
                <p class="note" class:problem={!!problem} role={problem ? 'alert' : undefined}>
                    {problem || (other?.formatted ? `${other.name} is on the cable.` : `The memory card of ${other?.name} needs a format.`)}
                </p>
            {/if}
            <Card>
                <div class="rows">
                    <div class="row">
                        <span class="label">Sync</span>
                        <div>
                            {#if connected && deviceSync.running}
                                <p class="syncing"><span class="turning"><Icon name="sync" size={16} /></span>Syncing</p>
                                <p class="second">{lastSync(device.at)}</p>
                            {:else if deviceSync.problem}
                                {#if !connected}<p>{lastSync(device.at)}</p>{/if}
                                <p class="problem" class:second={!connected} role="alert">{deviceSync.problem}</p>
                            {:else if connected}
                                <p>{held.waiting.length || held.leaving ? `${plural(held.waiting.length + held.leaving, 'route')} to sync.` : 'In sync.'} {lastSync(device.at)}.</p>
                                {#if did}<p class="second">{did}</p>{/if}
                            {:else}
                                <p>{lastSync(device.at)}</p>
                            {/if}
                        </div>
                        {#if connected}
                            <div><button type="button" class="obc-key obc-small" onclick={() => deviceSync.run()} disabled={busy}>{deviceSync.problem ? 'Try again' : 'Sync now'}</button></div>
                        {/if}
                    </div>
                    {#if connected}
                        {#if device.at !== null}
                        <div class="row">
                            <span class="label">Routes</span>
                            <div>
                                <p>{device.routes} on the device</p>
                                {#if held.sent.length}<p class="second">{@render links(held.sent)}{#if more > 0}{` and ${more} more`}{/if}</p>{/if}
                            </div>
                        </div>
                        {/if}
                        <div class="row">
                            <span class="label">Tracks</span>
                            <div>
                                <p>{held.rides ? `${held.rides} in your library came from this device` : 'None in your library came from this device'}</p>
                                {#if held.last !== null}<p class="second">The last on {day(new Date(held.last * 1000))}</p>{/if}
                            </div>
                        </div>
                        <div class="row">
                            <span class="label">Memory card</span>
                            <div>
                                {#if device.at !== null}
                                    {#if storage}<p>{formatBytes(storage.freeBytes)} free of {formatBytes(storage.totalBytes)}</p>{/if}
                                    <div class="bar" class:measured={!!storage} aria-hidden="true">
                                        {#each parts as part (part.label)}
                                            {#if part.bytes}<span style:flex-grow={part.bytes} style:background={part.colour}></span>{/if}
                                        {/each}
                                        {#if otherUsed}<span class="other-used" style:flex-grow={otherUsed}></span>{/if}
                                        {#if storage?.freeBytes}<span class="free" style:flex-grow={storage.freeBytes}></span>{/if}
                                    </div>
                                {/if}
                                <!-- In the place of the legend, so the row keeps its height. -->
                                {#if formatting}
                                    <p class="second syncing"><span class="turning"><Icon name="sync" size={16} /></span>Formatting</p>
                                {:else if device.at !== null}
                                    <p class="second legend">
                                        {#each parts as part (part.label)}<span><i style:background={part.colour}></i>{part.label} {formatBytes(part.bytes)}</span>{/each}
                                    </p>
                                {/if}
                                {#if formatProblem}<p class="second problem" role="alert">{formatProblem}</p>{/if}
                            </div>
                            <div><button type="button" class="obc-key obc-small" onclick={askFormat} disabled={busy}>Format</button></div>
                        </div>
                        {@render mapRow(true)}
                        {#if session?.client}
                            <div class="row">
                                <span class="label">Software</span>
                                <Software client={session.client} running={session.info?.firmwareRevision ?? null} busy={deviceSync.running || !!deviceSync.map || formatting} bind:working={updating} notice={softwareNotice?.serial === device.serial ? softwareNotice.text : null} report={reportSoftware(device.serial)} />
                            </div>
                        {/if}
                    {:else}
                        <div class="row">
                            <span class="label">Waits for the device</span>
                            <div>
                                <p>{#if held.waiting.length}{plural(held.waiting.length, 'route')}: {@render links(held.waiting)}{:else}Nothing{/if}</p>
                                {#if held.leaving}<p class="second">{plural(held.leaving, 'route')} to remove from the device</p>{/if}
                            </div>
                        </div>
                        {@render mapRow(false)}
                        {#if softwareNotice?.serial === device.serial}
                            <div class="row"><span class="label">Software</span><p class="second" role="status">{softwareNotice.text}</p></div>
                        {/if}
                        <p class="hint">Routes go to the device when you connect it.</p>
                    {/if}
                </div>
            </Card>
        </div>
    {:else}
        <div class="side">
            {#if view === 'loading'}
                <h1>{device ? deviceName(device.serial) : 'Device'}</h1>
            {:else if view === 'cannot'}
                <h1>This browser cannot connect to the device</h1>
                <p class="lead">The cable connection works in Chrome and in Edge. Your routes and tracks are stored in this browser, and another browser does not have them.</p>
                <div class="aside"><b>What works here</b><p>Plan routes, keep tracks, and export GPX and FIT files. Only the cable connection is missing.</p></div>
            {:else}
                <h1>Connect your OpenBikeComputer</h1>
                <p class="lead">{!other ? 'Connect it with the USB cable. Then press the button, and choose the device in the window of the browser.'
                    : other.formatted ? `${other.name} is on the cable.` : `${other.name} is on the cable. Its memory card needs a format.`}</p>
                {@render connectButton('Connect a device')}
                {#if error || formatProblem}<p class="problem" role="alert">{error ?? formatProblem}</p>{/if}
                <div class="aside">
                    <b>You have no OpenBikeComputer?</b>
                    <p>All of this product works without one. Take a route to another device as a GPX or FIT file from its page.</p>
                    <a href={siteBase}>What the OpenBikeComputer is<Icon name="arrow" size={16} /></a>
                </div>
            {/if}
        </div>
    {/if}
</main>

{#if erasing}
    <Window title={`Format the memory card of ${deviceName(erasing.serial)}?`} onClose={() => erasing = null}>
        {#snippet children(close)}
            <p>The format erases the map, the routes and the tracks on the memory card. The device then starts again.</p>
            <div class="window-buttons">
                <button type="button" class="obc-key obc-quiet" onclick={close}>Cancel</button>
                <button type="button" class="obc-key obc-danger" onclick={() => void format()} disabled={busy}>Format</button>
            </div>
        {/snippet}
    </Window>
{/if}

{#if asking && held.next}
    <Window title="Send the map?" onClose={() => asking = false}>
        {#snippet children(close)}
            <p>This browser saves data. The map is a download of {formatBytes(held.next!.bytes)}.</p>
            <div class="window-buttons">
                <button type="button" class="obc-key obc-quiet" onclick={close}>Not now</button>
                <button type="button" class="obc-key obc-amber" onclick={() => { close(); deviceSync.sendMap(); }}>Download and send</button>
            </div>
        {/snippet}
    </Window>
{/if}

<style>
    /* The device and what the page says of it are one block in the middle of the page, the same in each state. */
    main {
        display: grid;
        grid-template-columns: auto minmax(0, 600px);
        gap: 56px;
        align-items: start;
        justify-content: center;
        padding: clamp(24px, 10vh, 96px) 24px 32px;
    }
    /* Before a first connection a small device and the text stand side by side in a band under the bar. */
    main.intro {
        grid-template-columns: auto 400px;
        gap: 90px;
        align-items: center;
        min-height: 500px;
        padding-block: 0;
    }
    /* The rim and the buttons of the drawing lie outside its box. */
    .stage {
        padding: 6px 19px 0;
    }
    .intro .stage {
        --device-h: 290px;
    }
    .side {
        display: flex;
        flex-direction: column;
        gap: 14px;
    }
    .intro .side {
        align-items: start;
        gap: 0;
    }
    h1 {
        margin: 0;
        font: 800 28px/1.45 var(--sans);
        letter-spacing: -.01em;
    }
    p {
        margin: 0;
    }
    a {
        color: var(--ink);
    }
    .problem {
        color: var(--coral);
    }

    .lead {
        margin-top: 8px;
        color: var(--ink-soft);
    }
    .intro .obc-key {
        margin-top: 16px;
    }
    .intro .problem {
        margin-top: 12px;
    }
    .aside {
        display: flex;
        flex-direction: column;
        align-items: start;
        align-self: stretch;
        margin-top: 24px;
        padding-top: 16px;
        border-top: 1px solid var(--line);
    }
    .aside p {
        margin-top: 2px;
        color: var(--ink-soft);
        font-size: 14px;
    }
    .aside a {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        margin-top: 6px;
        font-weight: 700;
        text-underline-offset: 3px;
    }

    header {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 8px 16px;
    }
    .state {
        display: flex;
        align-items: center;
        gap: 7px;
        color: var(--ink-soft);
    }
    .dot {
        width: 9px;
        height: 9px;
        border: 1.5px solid var(--ink-soft);
        border-radius: 50%;
    }
    .dot.on {
        border-color: var(--connected);
        background: var(--connected);
    }
    .actions {
        margin-left: auto;
    }
    .note {
        color: var(--ink-soft);
    }
    .rows {
        margin: -16px 0;
    }
    .row {
        display: grid;
        grid-template-columns: 136px minmax(0, 1fr) auto;
        gap: 4px 16px;
        align-items: start;
        padding: 16px 0;
    }
    .row + .row {
        border-top: 1px solid var(--line);
    }
    /* The label is quiet: the value is what the rider reads. */
    .label, .second, .hint {
        color: var(--ink-soft);
    }
    .second, .hint {
        font-size: 13px;
    }
    .second {
        margin-top: 4px;
    }
    .second:first-child {
        margin-top: 0;
    }
    .second.problem {
        color: var(--coral);
    }
    .hint {
        padding: 14px 0 16px;
        border-top: 1px solid var(--line);
    }
    /* A key is as high as the two lines beside it, so it does not make its row higher. */
    .row .obc-key {
        margin: -3px 0;
    }
    .syncing {
        display: flex;
        align-items: center;
        gap: 6px;
    }
    .turning {
        display: inline-grid;
        animation: turn 1.2s linear infinite;
    }
    /* "Send the map" and "Stop" have one width, and the bar stands where the link of the row is: the row and the
       rows under it do not move when a send starts. */
    .map {
        min-width: 116px;
    }
    .progress {
        height: 4px;
        margin: 12px 0 7px;
        overflow: hidden;
        border-radius: 2px;
        background: var(--tan-2);
    }
    .progress span {
        display: block;
        height: 100%;
        background: var(--water);
    }
    @keyframes turn {
        to { transform: rotate(360deg); }
    }
    @media (prefers-reduced-motion: reduce) {
        .turning { animation: none; }
    }
    /* The used parts only: the cable reports no card size. A small part keeps a few pixels. */
    .bar {
        display: flex;
        gap: 2px;
        height: 10px;
        margin-top: 5px;
    }
    .bar span {
        flex-basis: 0;
        min-width: 4px;
        border-radius: 2px;
    }
    .bar.measured { gap: 0; overflow: hidden; border-radius: 2px; }
    .bar.measured span { min-width: 0; border-radius: 0; }
    .bar .other-used { background: var(--ink-soft); }
    .bar .free { background: var(--line); }
    .legend {
        display: flex;
        flex-wrap: wrap;
        gap: 4px 16px;
    }
    .legend span {
        display: flex;
        align-items: center;
        gap: 6px;
    }
    .legend i {
        width: 10px;
        height: 10px;
        border-radius: 2px;
    }

    @media (max-width: 900px) {
        main, main.intro {
            grid-template-columns: minmax(0, 1fr);
            gap: 20px;
            min-height: 0;
            padding: 16px 16px 24px;
        }
        /* The name and the key come first, then the device, smaller, then the rows. */
        .known { display: contents; }
        .known header, .known .note { order: -1; }
        .stage {
            --device-h: 300px;
            justify-self: center;
        }
        .intro .side {
            justify-self: center;
            max-width: 400px;
        }
        .row { grid-template-columns: minmax(0, 1fr) auto; }
        .label { grid-column: 1 / -1; }
    }
</style>
