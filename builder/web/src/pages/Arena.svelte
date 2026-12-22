<!-- A page of the dev server: two routes between the same places, by two engines that the page names after the answer. The
     answers go to the folder of `vite/arena.ts`. -->
<script lang="ts">
    import { onMount, untrack } from 'svelte';
    import PlannerMap from '../components/planner/PlannerMap.svelte';
    import PlannerSelect from '../components/planner/PlannerSelect.svelte';
    import type { TrailViewRoute } from '../components/planner/TrailViewWindow.svelte';
    import { ACTIVITIES, ENGINES, lastVotes, letterPlaces, profileOf, runs, shownRoutes, stripes, tallies, trace, viewAlong, voteOf, type Answer, type Pair, type Round, type Vote } from '../lib/planner/arena';
    import { config } from '../lib/planner/map-data';
    import type { Coordinate, MapPoint, MapSegment } from '../lib/planner/map-types';
    import { profileEntry } from '../lib/trailview/route/profile';
    import { routeKindTitles } from '../lib/planner/route-overlays';
    import { hasTrailView, loadTrailView } from '../lib/planner/trailview';
    import { appearance } from '../lib/theme.svelte';
    import type { View } from '../lib/trailview/view';
    import Icon from '../lib/ui/Icon.svelte';
    import Switch from '../lib/ui/Switch.svelte';
    import Window from '../lib/ui/Window.svelte';

    let { active }: { active: boolean } = $props();

    // Two of `ROUTE_COLORS`, which stay apart from each other and from the map; neither is the colour of the plan's route.
    const COLOURS = ['#1f5fd6', '#d63a00'], LETTERS = ['A', 'B'];
    /** The km of a stripe: on the map 14 px at the latitude of the Alps, which is this many at zoom 0; and in TrailView. */
    const STRIPE_AT_ZOOM_0 = 750, STRIPE_IN_TRAILVIEW = 0.15;
    const ANSWERS: { pick: Answer; label: string }[] = [{ pick: 'a', label: 'A' }, { pick: 'b', label: 'B' }, { pick: 'same', label: 'No real difference' }, { pick: 'bad', label: 'Both bad' }];

    let round = $state.raw<Round>(), votes = $state.raw<Vote[]>([]), failure = $state('');
    let activity = $state('all'), id = $state(''), note = $state(''), signed = $state(true), zoom = $state(11);
    let results = $state(false);
    let map = $state<PlannerMap>();

    const judged = $derived(lastVotes(votes, round?.round ?? ''));
    const pairs = $derived(round?.pairs.filter(one => activity === 'all' || one.activity === activity) ?? []);
    const done = $derived(pairs.filter(one => judged.has(one.id)).length);
    const pair = $derived(pairs.find(one => one.id === id));
    const answered = $derived(judged.get(id)?.pick);
    const network = $derived(pair?.activity === 'hiking' || pair?.activity === 'mtb' ? pair.activity : 'cycling');

    const shown = $derived(pair && shownRoutes(round!.round, pair));
    const traces = $derived(shown && trace(shown));
    const profiles = $derived(shown?.map(profileOf) ?? []);
    const heights = $derived(profiles.flatMap(profile => profile.heights).filter(height => height !== null));
    const low = $derived(Math.min(...heights)), high = $derived(Math.max(...heights));
    const segments = $derived(traces?.flatMap((one, i): MapSegment[] =>
        runs(one.line, stripes(one, COLOURS[i], COLOURS, STRIPE_AT_ZOOM_0 / 2 ** zoom))
            .map(({ colour, coordinates }) => ({ coordinates, color: colour, legEndId: LETTERS[i], day: 1, leg: 'routed' }))) ?? []);
    const coordinates = $derived(traces?.flatMap(one => one.line) ?? []);
    const points = $derived<MapPoint[]>(pair && traces ? [
        { id: 'start', kind: 'start', label: pair.from, coordinate: traces[0].line[0], named: true, fixed: true },
        { id: 'finish', kind: 'finish', label: pair.to, coordinate: traces[0].line.at(-1)!, named: true, fixed: true },
        // Not at the same share of the way, so that the letters of two lines side by side do not cover each other.
        ...traces.flatMap((one, i) => letterPlaces(one, i ? 0.6 : 0.4).map((coordinate, k): MapPoint =>
            ({ id: `${LETTERS[i]}${k}`, kind: 'night', label: `TrailView of ${LETTERS[i]} from here`, markerLabel: LETTERS[i], color: COLOURS[i], coordinate, fixed: true }))),
    ] : []);

    /** The line of a height profile in a box of 1000 × 100, which the longer route fills. */
    function path(profile: (typeof profiles)[number]): string {
        const length = Math.max(...profiles.map(one => one.length));
        return profile.heights.map((height, i) => height === null ? '' :
            `${(profile.heights[i - 1] ?? null) === null ? 'M' : 'L'}${profileEntry(profile, i) / length * 1000} ${98 - (height - low) / (high - low || 1) * 96}`).join('');
    }

    function show(next: Pair | undefined) {
        id = next?.id ?? '';
        note = judged.get(id)?.note ?? '';
    }
    /** The next pair without an answer, from the place of the current one on and then from the start. */
    const open = () => {
        const at = pairs.findIndex(one => one.id === id) + 1;
        return [...pairs.slice(at), ...pairs.slice(0, at)].find(one => !judged.has(one.id));
    };
    function step(by: number) {
        const next = pairs[pairs.findIndex(one => one.id === id) + by];
        if (next) show(next);
    }
    function choose(next: string) {
        activity = next;
        if (!pair) show(open() ?? pairs[0]);
    }

    /** The save of the last answer: the next one waits for it, so the file ends with the last answer. */
    let saved = Promise.resolve();
    function vote(pick: Answer) {
        if (!pair) return;
        const given = voteOf(round!.round, pair, pick, note);
        saved = saved.then(() => save(given));
    }
    async function save(given: Vote) {
        failure = '';
        try {
            const response = await fetch('/arena/votes', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(given) });
            if (!response.ok) throw new Error(`status ${response.status}`);
            votes = [...votes, given];
        } catch (error) {
            failure = `The answer is not saved: ${error instanceof Error ? error.message : error}.`;
        }
    }

    onMount(async () => {
        try {
            const [first, second] = await Promise.all(['pairs', 'votes'].map(name => fetch(`/arena/${name}.json`)));
            if (!first.ok) throw new Error('There is no pairs.json in the folder of the Arena');
            if (!second.ok) throw new Error('The answers in votes.jsonl cannot be read');
            [round, votes] = [await first.json(), await second.json()];
            show(open() ?? pairs[0]);
        } catch (error) {
            failure = `${error instanceof Error ? error.message : error}.`;
        }
    });
    $effect(() => { void coordinates; untrack(() => map?.fitRoute()); });

    let trailView = $state.raw<{ component: typeof import('../components/planner/TrailViewWindow.svelte').default; origin: [number, number]; view: View; routes: TrailViewRoute[] }>();
    let trailViewKey = $state<HTMLButtonElement>(), opening = $state(false), selected = $state<string>();

    /** Opens TrailView with a view of both lines, or with one along a line from its letter on the map. */
    async function openTrailView(letter?: Coordinate) {
        if (opening || !traces || !trailViewKey) return;
        opening = true;
        failure = '';
        const box = trailViewKey.getBoundingClientRect(), from = id, i = letter ? traces.findIndex(one => one.line.includes(letter)) : -1;
        const along = letter && viewAlong(traces[i], profiles[i], letter);
        try {
            const routes = traces.map((one, i): TrailViewRoute =>
                ({ id: LETTERS[i], line: one.line, profile: profiles[i], colour: COLOURS[i], colours: stripes(one, COLOURS[i], COLOURS, STRIPE_IN_TRAILVIEW) }));
            const [chunk, { default: component }] = await Promise.all([loadTrailView(), import('../components/planner/TrailViewWindow.svelte')]);
            // A summer morning: snow and bare trees would hide the ways. The size is that of the window.
            const light = { date: `${new Date().getFullYear()}-07-15`, time: '10:00', weather: 'sunny' } as const;
            const view = along ? { ...along, ...light, debug: 'off', plan: 'off' } as const
                : await chunk.coverView(routes.map(route => route.line), config, { width: innerWidth - 64, height: innerHeight - 64, ...light });
            if (id !== from) return;
            selected = undefined;
            if (view) trailView = { component, origin: [box.left + box.width / 2, box.top + box.height / 2], view, routes };
            else failure = 'TrailView has no view of these routes.';
        } catch (error) {
            console.error('TrailView:', error);
            failure = 'TrailView could not start. Try again.';
        } finally {
            opening = false;
        }
    }

    // In the capture phase, so that the arrow keys change the pair also while the map or a key of the page has the focus.
    function key(event: KeyboardEvent) {
        // The note, an open list and an open window keep their keys.
        const busy = event.target instanceof Element && event.target.closest('input, [aria-expanded="true"]') || document.querySelector('dialog[open]');
        if (!active || busy || event.repeat || event.ctrlKey || event.metaKey || event.altKey) return;
        const answer = ANSWERS[Number(event.key) - 1];
        if (answer) vote(answer.pick);
        else if (event.key === 'ArrowLeft') step(-1);
        else if (event.key === 'ArrowRight') step(1);
        else if (event.key.toLowerCase() === 't') void openTrailView();
        else return;
        event.preventDefault();
        event.stopPropagation();
    }
</script>

<svelte:window onkeydowncapture={key} />

{#snippet letter(i: number)}<span class="letter" style:background={COLOURS[i]}>{LETTERS[i]}</span>{/snippet}

<div class="arena">
    <section aria-label="Pair">
        <header>
            <PlannerSelect label="Activity" value={activity} onChange={choose}
                options={[{ value: 'all', label: 'All activities' }, ...Object.entries(ACTIVITIES).filter(([value]) => round?.pairs.some(one => one.activity === value)).map(([value, label]) => ({ value, label }))]} />
            <span class="progress" title="Answered">{done} of {pairs.length}</span>
            <button type="button" class="obc-key obc-small obc-quiet" onclick={() => results = true}>Results</button>
        </header>
        {#if pair && shown}
            <div class="title">
                <p>{ACTIVITIES[pair.activity]}{pair.preset ? `, ${pair.preset}` : ''}</p>
                <h1>{pair.from} to {pair.to}</h1>
            </div>
            {#each shown as route, i (i)}
                <div class="route">
                    {@render letter(i)}
                    <div class="obc-figs">
                        <div class="obc-fig"><b>{route.km.toFixed(1)}<small>km</small></b><span>Distance</span></div>
                        <div class="obc-fig"><b>{Math.round(route.up)}<small>m</small></b><span>Up</span></div>
                        <div class="obc-fig"><b>{Math.round(route.down)}<small>m</small></b><span>Down</span></div>
                    </div>
                </div>
            {/each}
            {#if heights.length}<div class="profile">
                <svg viewBox="0 0 1000 100" preserveAspectRatio="none" role="img" aria-label="Height profile of A and B">
                    {#each profiles as profile, i (i)}<path d={path(profile)} stroke={COLOURS[i]} />{/each}
                </svg>
                <span>{Math.round(high)} m</span><span>{Math.round(low)} m</span>
            </div>{/if}
            {#if hasTrailView(config)}
                <button type="button" class="obc-key obc-amber" bind:this={trailViewKey} aria-busy={opening} aria-keyshortcuts="T" onclick={() => openTrailView()}>
                    <Icon name="binoculars" size={18} />{opening ? 'TrailView opens…' : 'TrailView'}<kbd class="obc-kbd">T</kbd>
                </button>
            {:else}
                <p class="obc-line">TrailView needs a browser with WebGPU.</p>
            {/if}
            <div class="answers" role="group" aria-label="Which one do you like more?">
                <label class="obc-field"><input type="text" bind:value={note} maxlength="1000" placeholder="Note" aria-label="Note" autocomplete="off"
                    onchange={() => { if (answered) vote(answered); }}
                    onkeydown={event => { if (event.key === 'Enter' || event.key === 'Escape') event.currentTarget.blur(); }} /></label>
                {#each ANSWERS as { pick, label }, i (pick)}
                    {@const name = answered && i < 2 ? ENGINES[shown[i].engine] : ''}
                    <button type="button" class="obc-key" class:big={i < 2} aria-pressed={answered === pick} aria-label={name ? `${label}: ${name}` : label} aria-keyshortcuts={`${i + 1}`}
                        onclick={() => vote(pick)}>
                        {#if i < 2}{@render letter(i)}{:else}{label}{/if}{#if name}<b>{name}</b>{:else}<kbd class="obc-kbd">{i + 1}</kbd>{/if}
                    </button>
                {/each}
            </div>
            <div class="steps">
                <button type="button" class="obc-key obc-small" disabled={pair === pairs[0]} onclick={() => step(-1)}><Icon name="back" size={16} />Back</button>
                <button type="button" class="obc-key obc-small" class:obc-amber={answered} disabled={pair === pairs.at(-1)} onclick={() => step(1)}>Next<Icon name="arrow" size={16} /></button>
            </div>
            <Switch bind:checked={signed} label={routeKindTitles[network]} />
        {/if}
        {#if failure}<p class="obc-line obc-warn" role="alert">{failure}</p>{/if}
        {#if round && done === pairs.length}<p class="obc-line" role="status">All pairs have an answer.</p>{/if}
    </section>
    <div class="map">
        {#if pair}
            <PlannerMap bind:this={map} {segments} {coordinates} {points} {active} theme={appearance.dark ? 'dark' : 'light'}
                mapOverlays={{ network: signed ? network : 'none', access: false }} accessMode={network === 'hiking' ? 'walking' : 'cycling'}
                onZoom={now => zoom = Math.round(now)} onPointSelect={point => {
                    const letter = points.find(one => one.id === point && one.kind === 'night');
                    if (letter) void openTrailView(letter.coordinate);
                }}>
                {#snippet popup()}{/snippet}
            </PlannerMap>
            <div class="controls">
                <div class="obc-join obc-column">
                    <button type="button" class="obc-key obc-square" aria-label="Zoom in" onclick={() => map?.zoomBy(1)}><Icon name="plus" /></button>
                    <button type="button" class="obc-key obc-square" aria-label="Zoom out" onclick={() => map?.zoomBy(-1)}><Icon name="minus" /></button>
                </div>
                <button type="button" class="obc-key obc-square" aria-label="Show both routes" title="Show both routes" onclick={() => map?.fitRoute()}><Icon name="fit" /></button>
            </div>
        {/if}
    </div>
</div>

{#if trailView}
    <trailView.component origin={trailView.origin} view={trailView.view} routes={trailView.routes} {selected} onselect={line => selected = line}
        onClose={() => trailView = undefined}>
        {#snippet card()}
            <div class="legend obc-join">
                {#each LETTERS as name, i (name)}
                    <button type="button" class="obc-key" aria-label={`Show ${name} bold`} aria-pressed={selected === name}
                        onclick={() => selected = selected === name ? undefined : name}>{@render letter(i)}<span class="swatch" style:background={COLOURS[i]}></span></button>
                {/each}
            </div>
        {/snippet}
    </trailView.component>
{/if}

{#if results}
    <Window title="Results" onClose={() => results = false}>
        {#if !judged.size}<p>No answers yet.</p>{/if}
        {#each Object.entries(ACTIVITIES).filter(([kind]) => [...judged.values()].some(one => one.activity === kind)) as [kind, name] (kind)}
            <h3>{name}</h3>
            <table>
                <thead><tr><th scope="col">Engines</th><th scope="col">Won</th><th scope="col">No difference</th><th scope="col">Both bad</th></tr></thead>
                <tbody>
                    {#each tallies(judged.values()).filter(one => one.activity === kind) as { engines, wins, same, bad } (engines.join())}
                        <tr><th scope="row">{engines.map(engine => ENGINES[engine]).join(' : ')}</th><td>{wins.join(' : ')}</td><td>{same}</td><td>{bad}</td></tr>
                    {/each}
                </tbody>
            </table>
            <ul>
                {#each [...judged.values()].filter(one => one.activity === kind && one.note) as { pair: of, winner, note } (of)}
                    {@const about = round?.pairs.find(one => one.id === of)}
                    <li><b>{about ? `${about.from} to ${about.to}` : of}</b> {winner === 'same' ? 'No difference' : winner === 'bad' ? 'Both bad' : ENGINES[winner]}: {note}</li>
                {/each}
            </ul>
        {/each}
    </Window>
{/if}

<style>
    .arena {
        display: grid;
        grid-template-columns: 340px minmax(0, 1fr);
        height: 100%;
    }
    section {
        display: flex;
        flex-direction: column;
        gap: 14px;
        min-height: 0;
        padding: 14px 16px 16px;
        overflow: auto;
        border-right: 1px solid var(--line);
        background: var(--panel);
    }
    section > :global(*) {
        flex: none;
    }
    header, .route, .steps {
        display: flex;
        align-items: center;
        gap: 12px;
    }
    .progress {
        margin-left: auto;
        font: 700 14px/1 var(--mono);
        font-variant-numeric: tabular-nums;
    }
    .title p, h1 {
        margin: 0;
    }
    .title p {
        color: var(--ink-soft);
        font-size: 14px;
    }
    h1 {
        font-size: 22px;
        line-height: 1.2;
        text-wrap: balance;
    }
    .letter {
        display: grid;
        flex: none;
        place-items: center;
        width: 26px;
        height: 26px;
        border-radius: 50%;
        color: var(--on-place-dot);
        font: 700 14px/1 var(--sans);
    }
    .obc-figs > .obc-fig {
        padding: 0 14px;
    }
    .obc-figs > .obc-fig:first-child {
        padding-left: 0;
    }
    .profile {
        display: grid;
        grid-template-columns: 1fr auto;
        gap: 0 8px;
        color: var(--ink-soft);
        font: 400 12px/1 var(--mono);
        text-align: right;
    }
    .profile svg {
        grid-row: 1 / 3;
        width: 100%;
        height: 84px;
        border-bottom: 1px solid var(--line);
    }
    .profile span:last-child {
        align-self: end;
    }
    path {
        fill: none;
        stroke-width: 2;
        stroke-linejoin: round;
        vector-effect: non-scaling-stroke;
    }
    .answers {
        display: grid;
        grid-template-columns: 1fr 1fr;
        gap: 10px;
    }
    .answers .obc-field {
        grid-column: 1 / -1;
        height: 38px;
    }
    .answers button {
        padding: 0 8px;
        font-size: 14px;
    }
    .answers button.big {
        height: 52px;
    }
    .steps button {
        flex: 1;
    }
    .map {
        position: relative;
        min-width: 0;
    }
    .controls {
        position: absolute;
        top: 12px;
        right: 12px;
        z-index: 4;
        display: flex;
        flex-direction: column;
        gap: 8px;
    }
    .swatch {
        width: 36px;
        height: 4px;
        border-radius: 2px;
    }
    h3 {
        margin: 16px 0 6px;
        font-size: 16px;
    }
    table {
        width: 100%;
        border-collapse: collapse;
        font-size: 14px;
    }
    th, td {
        padding: 6px 0;
        border-bottom: 1px solid var(--line);
        text-align: left;
    }
    thead th {
        color: var(--ink-soft);
        font-weight: 400;
    }
    td {
        font-family: var(--mono);
        font-variant-numeric: tabular-nums;
    }
    ul {
        margin: 8px 0 0;
        padding: 0;
        list-style: none;
        font-size: 14px;
    }
    li {
        padding: 4px 0;
    }
</style>
