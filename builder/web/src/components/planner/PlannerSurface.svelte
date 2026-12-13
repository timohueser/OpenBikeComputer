<script lang="ts">
    import SurfaceLegend from './SurfaceLegend.svelte';
    import { surfaceBarColors as colors, surfaceRuns, surfaceShares, surfaceWindow } from '../../lib/planner/surface-data';
    import type { RoutingLine, Surface } from '../../lib/planner/routing';
    import { axisLeft, axisProgress, axisWidth } from '../../lib/planner/profile-axis';
    import { noteDistance } from '../../lib/planner/route-closures';
    import type { ActivityWords } from '../../lib/planner/riding-profiles';
    let { line, total, from, to, words, lit = $bindable(), onHover }: {
        /** The words of the plan's activity. */
        words: ActivityWords; line?: RoutingLine; total: number; from: number; to: number;
        /** The surface of the legend entry under the pointer or with the focus. */
        lit?: Surface;
        onHover: (progress: number | null) => void;
    } = $props();
    const axis = $derived({ from, to });
    const helpId = $props.id();
    const runs = $derived(surfaceRuns(line));
    const visible = $derived(surfaceWindow(runs, from, to));
    const shares = $derived(surfaceShares(visible));
    const pushing = $derived(words.pushes ? visible.filter(run => run.pushing) : []);
    const pushingDistance = $derived(noteDistance(from === 0 && to === 1 ? line?.pushingKm ?? 0
        : pushing.reduce((km, run) => km + (run.to - run.from) * total, 0)));
    let position = $state<number | null>(null);
    const at = $derived(Math.max(from, Math.min(to, position ?? from)));
    const current = $derived(visible.find(run => run.to > at) ?? visible.at(-1));
    const access = $derived(current?.pushing == null ? 'Access unverified' : current.pushing && words.pushes ? 'Push bike' : words.moving);
    const description = $derived(current ? `${current.surface === 'Unknown' ? 'Unknown surface' : current.surface} · ${shares.find(share => share.surface === current.surface)?.percent || '<1'}% of the shown stretch · ${access}` : 'No surface data');
    function inspect(value: number) { if (!visible.length) return; position = Math.max(from, Math.min(to, value)); onHover(position); }
    function leave(event: PointerEvent) { if (document.activeElement !== event.currentTarget) { position = null; onHover(null); } }
    function key(event: KeyboardEvent) {
        const found = visible.findIndex(run => run.to > at);
        const index = found < 0 ? visible.length - 1 : found;
        let target;
        if (event.key === 'ArrowRight') target = visible[Math.min(visible.length - 1, index + 1)];
        else if (event.key === 'ArrowLeft') target = visible[Math.max(0, index - 1)];
        else if (event.key === 'Home') target = visible[0];
        else if (event.key === 'End') target = visible.at(-1);
        else return;
        event.preventDefault();
        if (target) inspect((target.from + target.to) / 2);
    }
</script>

<div class="surface">
    <strong>Surface</strong>
    <span class="visually-hidden" id={helpId}>Use the arrow keys to inspect adjacent surface and access sections. Percentages refer to the stretch that the bar shows. {#if words.pushes}The Push strip marks sections where you must push your bike.{/if}</span>
    <div class="bar" class:with-pushing={pushing.length > 0} role="slider" tabindex={visible.length ? 0 : -1} aria-label={words.pushes ? 'Surface and pushing along route' : 'Surface along route'} aria-describedby={helpId} aria-disabled={!visible.length} aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(at * 100)} aria-valuetext={description}
        onpointermove={(event) => { const box = event.currentTarget.getBoundingClientRect(); inspect(axisProgress(axis, event.clientX - box.left, box.width)); }}
        onclick={(event) => { const box = event.currentTarget.getBoundingClientRect(); inspect(axisProgress(axis, event.clientX - box.left, box.width)); }}
        onpointerleave={leave} onfocus={() => inspect(from)} onblur={() => { position = null; onHover(null); }} onkeydown={key}>
        <div class="track">
            {#each visible as run, i (i)}
                <span class:dim={lit && run.surface !== lit} style:left={axisLeft(axis, run.from)} style:width={axisWidth(axis, run.from, run.to)} style:background={colors[run.surface]}></span>
            {/each}
        </div>
        {#if pushing.length}
            <span class="push-label" aria-hidden="true">Push</span>
            <div class="push-track" aria-hidden="true">
                {#each pushing as run, i (i)}
                    <span style:left={axisLeft(axis, run.from)} style:width={axisWidth(axis, run.from, run.to)}></span>
                {/each}
            </div>
        {/if}
        {#if position !== null && current}<i style:left={axisLeft(axis, at)}></i>{/if}
    </div>
    <div class="row">
        <SurfaceLegend {shares} bind:lit current={position === null ? undefined : current?.surface} />
        {#if pushing.length}<span class="hint">{pushingDistance} pushing</span>{/if}
    </div>
</div>

<style>
    /* The strip shares the elevation plot's distance axis, even when the legend wraps. */
    .surface { display: grid; grid-template-columns: 54px minmax(0, 1fr); align-items: start; column-gap: 8px; margin-top: 4px; font-size: 13px; }
    strong { font-weight: 600; line-height: 24px; }
    .row { grid-column: 2; display: flex; align-items: end; column-gap: 12px; }
    .hint { margin-left: auto; color: var(--ink-soft); line-height: 20px; white-space: nowrap; }
    @container (max-width: 760px) {
        .row { grid-column: 1 / -1; }
        .row :global(ul) { column-gap: 8px; }
    }
    .bar { position: relative; height: 24px; cursor: crosshair; }
    .bar.with-pushing { height: 32px; }
    .track { position: absolute; top: 7px; left: 0; right: 0; height: 10px; overflow: hidden; border-radius: 2px; background: var(--tan-1); }
    .track span { position: absolute; height: 100%; }
    .track .dim { opacity: .2; }
    .push-label { position: absolute; top: 18px; right: calc(100% + 8px); color: var(--ink-soft); font-size: 11px; }
    .push-track { position: absolute; top: 22px; left: 0; right: 0; height: 5px; border-radius: 2px; background: var(--tan-1); }
    .push-track span { position: absolute; height: 100%; background: var(--ink-soft); }
    .bar i { position: absolute; top: 2px; bottom: 2px; width: 3px; transform: translateX(-50%); background: var(--ink); border: 1px solid var(--panel); border-radius: 2px; pointer-events: none; }
    .bar:focus-visible { outline: 2px solid var(--ink); outline-offset: 2px; }
    .bar[aria-disabled="true"] { cursor: default; }
</style>
