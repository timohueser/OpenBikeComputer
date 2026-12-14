<script lang="ts">
    import type { CliError } from "../../lib/data/cli";
    import { onMount } from "svelte";
    import { cardOf, named, titleOf } from "../../lib/data/contents";
    import { CliQuery } from "../../lib/data/query.svelte";
    import { day } from "../../lib/data/releases";
    import { ROAD_DATA } from "../../lib/data/screens";
    import { capital, count, list, short, size, span, type Review, type RunView, type Started, type Target } from "../../lib/data/shapes";
    import Action from "./Action.svelte";
    import Failure from "./Failure.svelte";
    import ReviewNote from "./ReviewNote.svelte";

    // The plan run: its downloads while it plans, then what the bake downloads, bakes again and
    // keeps, and what it costs against this computer. Start runs exactly the args of the review.
    let {
        plan,
        back,
        target,
        published,
        planned,
        memory,
        free,
        started,
    }: {
        plan: string;
        back: () => void;
        target: Target;
        published: string | null;
        planned: (result: Started) => void;
        memory: number | null;
        free: number | null;
        started: (run: string) => void;
    } = $props();

    // svelte-ignore state_referenced_locally
    const run = new CliQuery<RunView>(["runs", plan]);
    let stop = () => {};
    let now = $state(Date.now());
    onMount(() => {
        stop = run.poll(2_000);
        const tick = setInterval(() => (now = Date.now()), 1_000);
        return () => {
            stop();
            clearInterval(tick);
        };
    });
    const view = $derived(run.output);
    const live = $derived(view?.state === "running" || view?.state === "starting");
    $effect(() => {
        if (view && !live) stop();
    });
    const review = $derived(view?.state === "ok" ? (view.review as Review | null) : null);
    let rejected = $state<CliError | null>(null);
    const stale = $derived(rejected || (review && review.base !== (target.release?.serving.id ?? null)));
    const blocked = $derived(!review || !!review.machine.refusals.length || !!target.lock_error || !!(target.lock && !target.lock.died));

    const sourceName = (id: string) => (id === ROAD_DATA ? "Road data" : id);
    const layerOf = $derived(new Map(review?.layers.flatMap((layer) => layer.steps.map((step) => [step, layer.layer])) ?? []));
    /** The card of a step that bakes, else its layer. */
    function cardOfStep(step: string): string {
        const layer = layerOf.get(step) ?? step.split("/").slice(0, 2).join("/");
        return cardOf(layer) ?? layer;
    }
    const cards = (steps: string[]) => [...new Set(steps.map(cardOfStep))];

    /** One line for each source version; a source fetched per tile or area counts its params. */
    const downloads = $derived.by(() => {
        const rows = new Map<string, { source: string; version: string; parts: number; bytes: number | null }>();
        for (const { source, version, params, bytes } of review?.fetches ?? []) {
            const key = `${source}@${version}`;
            const row = rows.get(key) ?? { source, version, parts: 0, bytes: 0 };
            row.parts += Math.max(params.length, 1);
            row.bytes = row.bytes === null || bytes === null ? null : row.bytes + bytes;
            rows.set(key, row);
        }
        return [...rows.values()].map(({ source, version, parts, bytes }) =>
            [sourceName(source), day(version), ...(parts > 1 ? [`${parts} parts`] : []), bytes === null ? "size unknown" : size(bytes)].join(" · "),
        );
    });
    const baking = $derived(review?.layers.filter((layer) => layer.steps.length) ?? []);
    /** `a and b: WHY · c` for the contents that bake, by the causes of their layers. A layer that
     *  follows another says nothing new. */
    const why = $derived.by(() => {
        const texts = new Map<string, Set<string>>();
        for (const layer of baking) {
            const id = cardOf(layer.layer);
            if (!id) continue;
            const own = texts.get(id) ?? new Set();
            if (!layer.text.startsWith("follows ")) own.add(layer.text);
            texts.set(id, own);
        }
        const by = new Map<string, string[]>();
        for (const [id, own] of texts) {
            const text = [...own].join("; ");
            by.set(text, [...(by.get(text) ?? []), id]);
        }
        return [...by].map(([text, ids]) => (text ? `${named(ids, false)}: ${text}` : named(ids, false))).join(" · ");
    });
    const gone = $derived([...new Set(review?.layers.filter((layer) => !layer.steps.length).flatMap((layer) => cardOf(layer.layer) ?? []) ?? [])]);
    const on = $derived(review?.contents ?? []);
    const retained = $derived([...new Set(review?.retained.flatMap((layer) => cardOf(layer) ?? []) ?? [])]);
    /** The three contents with the longest step, by its estimate. */
    const long = $derived.by(() => {
        const longest = new Map<string, number>();
        for (const { step, estimate } of review?.bakes ?? []) {
            if (estimate) longest.set(cardOfStep(step), Math.max(longest.get(cardOfStep(step)) ?? 0, estimate.wall_ms));
        }
        return [...longest].sort((a, b) => b[1] - a[1]).slice(0, 3).map(([id, ms]) => `${named([id], false)} about ${span(ms)}`);
    });
    const heaviest = $derived.by(() => {
        const steps = (review?.bakes ?? []).filter((build) => build.estimate?.peak_rss_bytes != null);
        const top = steps.sort((a, b) => b.estimate!.peak_rss_bytes! - a.estimate!.peak_rss_bytes!)[0];
        return top ? named([cardOfStep(top.step)], false) : null;
    });
    const unknown = $derived(review?.cost.unknown.estimate ?? []);
    const guessed = $derived(review?.cost.unknown.guess ?? []);
    const incomplete = $derived(review?.cost.unknown.size.length || review?.cost.unknown.peak.length);
    const time = $derived.by(() => {
        if (!review) return "";
        if (review.bakes.length && unknown.length === review.bakes.length) return "Unknown";
        return `${unknown.length ? "≥" : "≈"} ${span(review.cost.wall_ms)}`;
    });
    const road = $derived(review?.sources.find((source) => source.source === ROAD_DATA)?.to ?? null);
    const formats = $derived(review?.layers.flatMap(({ layer, format }) =>
        format ? [`${titleOf(cardOf(layer) ?? layer)} ${format.from} → ${format.to}`] : []
    ) ?? []);
</script>

<div class="title">
    <div class="heading">
        <h2>Review local bake{review ? ` · ${review.coverage.to}` : ""}</h2>
        {#if review}<p class="soft">{list(on.map(titleOf))}{road ? ` · roads from ${day(road)}` : ""}</p>{/if}
    </div>
    <button type="button" onclick={back}>Back to choices</button>
</div>

{#if run.error}<Failure error={run.error} />{/if}

{#if view && !review}
    <div class="planning">
        <p>
            <b class={live ? "running" : view.state === "ok" ? "" : "missing"}>{live ? "Making the plan" : `The plan ${view.state}`}</b>
            <span class="soft"> · {span(live ? now - Date.parse(view.started) : (view.wall_ms ?? 0))}</span>
        </p>
        {#if view.fetches.length}
            <ul class="fetches">
                {#each view.fetches as fetch, i (i)}
                    <li>
                        <span>{sourceName(fetch.source)}</span>
                        <span class={fetch.error ? "missing" : fetch.bytes === null ? "running" : "soft"}
                            >{fetch.error ? fetch.error : fetch.bytes === null ? "downloading…" : size(fetch.bytes)}</span
                        >
                    </li>
                {/each}
            </ul>
        {/if}
        {#if view.error}<Failure error={view.error} />{/if}
        {#if !live && view.intent}<Action label="Review again" args={view.intent.review_args} primary folded ondone={planned} />{/if}
        {#if live}<Action label="Stop planning" args={["runs", plan, "--stop"]} folded ondone={() => void run.refresh()} />{/if}
    </div>
{:else if !view && !run.error}
    <p class="soft">Reading the plan…</p>
{/if}

{#if review}
    {@const coverage = review.coverage}
    {@const replacing = published && coverage.to !== published}
    <dl class="cost">
        <div>
            <dt>Estimated time</dt>
            <dd>{time}</dd>
        </div>
        <div>
            <dt>Peak memory{memory ? ` · ${size(memory)} total` : ""}</dt>
            <dd>{review.cost.peak_rss_bytes === null ? "Unknown" : `${guessed.length ? "≈ " : ""}${size(review.cost.peak_rss_bytes)}`}</dd>
        </div>
        <div>
            <dt>Disk{free !== null ? ` · ${size(free)} free` : ""}</dt>
            <dd>{size(review.cost.store_bytes)}</dd>
        </div>
    </dl>

    <div class="summary">
        <div>
            <h3>Local changes</h3>
            <dl class="facts">
                <dt>Coverage</dt>
                <dd>
                    {#if coverage.expansion}
                        Expands {coverage.from} to {coverage.to}. The bake covers the full selection.
                    {:else if coverage.changed && coverage.from}
                        <strong class="missing">{coverage.to} replaces {coverage.from}. This computer loses coverage outside the new area.</strong>
                    {:else}
                        {coverage.from ? "Unchanged" : coverage.to}
                    {/if}
                </dd>
                {#if review.added.length}<dt>Added</dt><dd>{list(review.added.map(titleOf))}</dd>{/if}
                <dt>Rebuild</dt><dd>{why ? capital(why) : "No layer changes"}</dd>
                {#if review.layers.some((layer) => layer.layer === "planner/routing" && layer.steps.length)}
                    <dt>Routing</dt><dd>Rebuilds across the entire region, including when elevation inputs change.</dd>
                {/if}
                {#if retained.length}<dt>Keep</dt><dd>{capital(named(retained, false))} · release <code>{short(review.base ?? "")}</code></dd>{/if}
                {#each review.keep as kept (kept.layer)}
                    <dt>As baked</dt><dd>{titleOf(cardOf(kept.layer) ?? kept.layer)} · {kept.text}</dd>
                {/each}
                {#if gone.length}<dt>Leaves out</dt><dd>{named(gone, false)}</dd>{/if}
                {#if review.notes.length}
                    <dt>Fallback</dt>
                    <dd>{#each review.notes as note (note.text)}<ReviewNote {note} region={review.settings.region} />{/each}</dd>
                {/if}
            </dl>
        </div>
        <div>
            <h3>Downloads and work</h3>
            <dl class="facts">
                <dt>Inputs</dt><dd>{downloads.length ? downloads.join(" · ") : "Already on disk"}</dd>
                {#if review.downloads.files}<dt>From release</dt><dd>{size(review.downloads.bytes)} in {count(review.downloads.files, "file")}</dd>{/if}
                <dt>Work</dt><dd>Up to {count(review.bakes.length, "step")} · {review.reused.length} cached · {review.kept} outputs retained</dd>
                {#if unknown.length || guessed.length || incomplete}
                    <dt>Estimates</dt>
                    <dd class="stale">
                        {#if unknown.length}Time excludes unmeasured steps for {named(cards(unknown), false)}.{/if}
                        {#if guessed.length}Time for {named(cards(guessed), false)} is based on other options.{/if}
                        {#if incomplete}Some disk or memory estimates are missing.{/if}
                    </dd>
                {/if}
            </dl>
        </div>
    </div>

    <div class:notice={replacing || formats.length > 0}>
        {#if replacing}
            <p><strong class="stale">Publishing later would replace {published} with {coverage.to}.</strong> <a href="#/releases">Check coverage on Releases</a></p>
        {/if}
        <p>This bake changes only this computer. {formats.length ? "Review format changes and app compatibility before publishing." : "Publishing requires a separate review."}</p>
    </div>

    {#if long.length || heaviest || formats.length || review.notes.length}
        <details>
            <summary>Technical details</summary>
            <dl class="facts">
                {#if long.length}<dt>The long steps</dt><dd>{long.join(" · ")}</dd>{/if}
                {#if heaviest}<dt>Peak memory</dt><dd>{heaviest}</dd>{/if}
                {#if formats.length}<dt>Formats</dt><dd>{list(formats)}</dd>{/if}
                {#each review.notes as note (note.text)}
                    <dt>{note.layer}</dt><dd>{note.text}</dd>
                {/each}
            </dl>
        </details>
    {/if}

    {#if review.machine.refusals.length}<p class="missing">This computer cannot bake this: {review.machine.refusals.join("; ")}</p>{/if}
    {#if target.lock && !target.lock.died}<p class="missing">The local folder is locked. Check Releases before starting.</p>{/if}

    <div class="start">
        {#if stale && view?.intent}
            {#if rejected}<Failure error={rejected} />{/if}
            <p class="stale">The review needs updating before you can bake.</p>
            <Action label="Review again" args={view.intent.review_args} primary folded ondone={planned} />
        {:else}
            <Action label="Start local bake" args={review.args} primary folded disabled={blocked || !!stale}
                onerror={(error) => (rejected = error)} ondone={(output: Started) => started(output.run)} />
            <span class="soft">You can close this page while the bake runs.</span>
        {/if}
    </div>
{/if}

<style>
    .planning {
        display: flex;
        flex-direction: column;
        gap: 8px;
    }
    .fetches {
        margin: 0;
        padding: 0;
        list-style: none;
    }
    .fetches li {
        display: flex;
        justify-content: space-between;
        gap: 12px;
        padding: 4px 0;
        border-bottom: 1px solid var(--line);
    }
    .heading { flex: 1; }
    h2 { font-size: 21px; line-height: 26px; }
    .cost {
        display: grid;
        grid-template-columns: repeat(3, minmax(0, 1fr));
        margin: 0;
        padding-block: 14px;
        background: var(--parchment);
        border-radius: 6px;
    }
    .cost div {
        display: grid;
        align-content: start;
        gap: 4px;
        padding-inline: clamp(8px, 2vw, 20px);
    }
    .cost div + div { border-left: 1px solid var(--line); }
    dt {
        color: var(--ink-soft);
        font-size: 13px;
    }
    dd { margin: 0; }
    .cost dd { grid-row: 1; font: 650 clamp(15px, 2vw, 20px)/1.3 var(--mono); }
    .summary {
        display: grid;
        grid-template-columns: repeat(2, minmax(0, 1fr));
        gap: 16px 32px;
    }
    h3 { font-size: 16px; }
    .facts {
        display: grid;
        grid-template-columns: fit-content(30%) minmax(0, 1fr);
        gap: 7px 16px;
        margin: 8px 0 0;
    }
    .start {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 8px 16px;
        border-top: 1px solid var(--parchment-3);
        padding-top: 14px;
    }
    @media (max-width: 760px) {
        h2 { font-size: 18px; line-height: 22px; }
        .title { display: grid; grid-template-columns: 1fr auto; gap: 4px; }
        .heading { display: contents; }
        .heading p { grid-area: 2 / 1 / 3 / -1; }
        .title button { padding-inline: 8px; font-size: 13px; }
        .summary { grid-template-columns: minmax(0, 1fr); }
        .cost dt { font-size: 12px; line-height: 16px; }
        .facts { column-gap: 12px; }
    }
</style>
