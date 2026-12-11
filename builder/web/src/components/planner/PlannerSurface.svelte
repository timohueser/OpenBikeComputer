<script lang="ts">
    import SurfaceLegend from './SurfaceLegend.svelte';
    import { surfaceBarColors as colors, surfaceRuns, surfaceShares, surfaceWindow } from '../../lib/planner/surface-data';
    import type { RoutingLine, Surface } from '../../lib/planner/routing';
    import { axisLeft, axisProgress, axisWidth } from '../../lib/planner/profile-axis';
    import { noteDistance } from '../../lib/planner/route-closures';
    import type { ActivityWords } from '../../lib/planner/riding-profiles';
    let { line, from, to, words, lit = $bindable(), onHover }: {
        /** The words of the plan's activity. */
        words: ActivityWords; line?: RoutingLine; from: number; to: number;
        /** The surface of the legend entry under the pointer or with the focus. */
        lit?: Surface;
        onHover: (progress: number | null) => void;
    } = $props();
    const axis = $derived({ from, to });
    const helpId = $props.id();
    const runs = $derived(surfaceRuns(line));
    const visible = $derived(surfaceWindow(runs, from, to));
    const shares = $derived(surfaceShares(visible));
    const hasPushing = $derived(words.pushes && runs.some(run => run.pushing));
    const pushingDistance = $derived(noteDistance(line?.pushingKm ?? 0));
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
    <span class="sr-only" id={helpId}>Use the arrow keys to inspect adjacent surface and access sections. Percentages refer to the stretch that the bar shows. {#if words.pushes}The Push strip marks sections where you must push your bike.{/if}</span>
    <div class="row">
        <div class="bar" class:with-pushing={hasPushing} role="slider" tabindex={visible.length ? 0 : -1} aria-label={words.pushes ? 'Surface and pushing along route' : 'Surface along route'} aria-describedby={helpId} aria-disabled={!visible.length} aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(at * 100)} aria-valuetext={description}
            onpointermove={(event) => { const box = event.currentTarget.getBoundingClientRect(); inspect(axisProgress(axis, event.clientX - box.left, box.width)); }}
            onclick={(event) => { const box = event.currentTarget.getBoundingClientRect(); inspect(axisProgress(axis, event.clientX - box.left, box.width)); }}
            onpointerleave={leave} onfocus={() => inspect(from)} onblur={() => { position = null; onHover(null); }} onkeydown={key}>
            <div class="track">
                {#each visible as run, i (i)}
                    <span class:dim={lit && run.surface !== lit} style:left={axisLeft(axis, run.from)} style:width={axisWidth(axis, run.from, run.to)} style:background={colors[run.surface]}></span>
                {/each}
            </div>
            {#if hasPushing}
                <span class="push-label" aria-hidden="true">Push</span>
                <div class="push-track" aria-hidden="true">
                    {#each visible.filter(run => run.pushing) as run, i (i)}
                        <span style:left={axisLeft(axis, run.from)} style:width={axisWidth(axis, run.from, run.to)}></span>
                    {/each}
                </div>
            {/if}
            {#if position !== null && current}<i style:left={axisLeft(axis, at)}></i>{/if}
        </div>
        <SurfaceLegend {shares} bind:lit current={position === null ? undefined : current?.surface} />
        <!-- At the pointer, the hint says the access of the stretch there. -->
        {#if position !== null && current}<span class="hint">{access}</span>{:else if hasPushing}<span class="hint">{pushingDistance} pushing</span>{/if}
    </div>
</div>

<style>
    /* The name in the column of the heights of the profile, the bar and its legend in one row beside it. */
    .surface { display: grid; grid-template-columns: 54px minmax(0, 1fr); align-items: start; column-gap: 8px; margin-top: 8px; font-size: 13px; }
    strong { font-weight: 600; line-height: 24px; }
    /* A narrow drawer wraps the legend under the bar. */
    .row { display: flex; flex-wrap: wrap; align-items: center; gap: 0 16px; min-height: 24px; }
    .hint { color: var(--ink-soft); }
    .bar { position: relative; flex: 1 1 200px; height: 24px; cursor: crosshair; }
    .bar.with-pushing { height: 36px; }
    .track { position: absolute; top: 7px; left: 0; right: 0; height: 10px; overflow: hidden; border-radius: 2px; background: var(--tan-1); }
    .track span { position: absolute; height: 100%; }
    .track .dim { opacity: .2; }
    .push-label { position: absolute; top: 20px; right: calc(100% + 8px); color: var(--ink-soft); font-size: 11px; }
    .push-track { position: absolute; top: 24px; left: 0; right: 0; height: 5px; border-radius: 2px; background: var(--tan-1); }
    .push-track span { position: absolute; height: 100%; background: var(--ink-soft); }
    .bar i { position: absolute; top: 2px; bottom: 2px; width: 3px; transform: translateX(-50%); background: var(--ink); border: 1px solid var(--panel); border-radius: 2px; pointer-events: none; }
    .bar:focus-visible { outline: 2px solid var(--ink); outline-offset: 2px; }
    .bar[aria-disabled="true"] { cursor: default; }
    .sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
</style>
