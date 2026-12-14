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
        target,
        published,
        planned,
        memory,
        free,
        started,
    }: {
        plan: string;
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
    const time = $derived.by(() => {
        if (!review) return "";
        if (review.bakes.length && unknown.length === review.bakes.length) return "time unknown";
        return `${unknown.length ? "at least" : "about"} ${span(review.cost.wall_ms)}`;
    });
    const road = $derived(review?.sources.find((source) => source.source === ROAD_DATA)?.to ?? null);
    /** `The bike computer maps change their format (19 → 20).` */
    const formats = $derived.by(() => {
        const changes = new Map<string, string[]>();
        for (const { layer, format } of review?.layers ?? []) {
            const id = cardOf(layer) ?? layer;
            if (format) changes.set(id, [...(changes.get(id) ?? []), `${format.from} → ${format.to}`]);
        }
        if (!changes.size) return null;
        const ids = [...changes.keys()];
        const plural = ids.length > 1 || titleOf(ids[0]).endsWith("s");
        return `${capital(named(ids))} ${plural ? "change their" : "changes its"} format (${[...changes.values()].flat().join("; ")}).`;
    });
    const share = (part: number | null, whole: number | null) => (part === null || !whole ? null : Math.min(part / whole, 1));
</script>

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
    <p class="lead"><b>{coverage.to}</b> · {list(on.map(titleOf))}{road ? ` · roads from ${day(road)}` : ""}</p>
    {#if coverage.changed}
        {#if coverage.expansion}
            <p>Expands {coverage.from} to {coverage.to}. The bake covers the full selection.</p>
        {:else}
            <p class="missing"><b>{coverage.to} replaces {coverage.from}.</b> This computer loses coverage outside the new area.</p>
        {/if}
    {:else if coverage.from}
        <p>Coverage stays the same.</p>
    {/if}
    {#if published && coverage.to !== published}
        <p class="stale">Publishing would replace {published} with {coverage.to}. Check for lost coverage on Releases.</p>
    {/if}
    {#if review.layers.some((layer) => layer.layer === "planner/routing" && layer.steps.length)}
        <p>Routing changes across the entire region, including when elevation inputs change.</p>
    {/if}
    <p>Only the local candidate changes. {published ? `Riders keep ${published} until a separate publication.` : "Publication is separate."}</p>
    <dl class="cost">
        <div>
            <dt>Time</dt>
            <dd>{time}</dd>
        </div>
        <div>
            <dt>Peak memory</dt>
            <dd>
                {review.cost.peak_rss_bytes === null ? "unknown" : `${guessed.length ? "about " : ""}${size(review.cost.peak_rss_bytes)}`}
                <span class="soft">{memory ? `of ${size(memory)}` : ""}{heaviest ? ` · ${heaviest}` : ""}</span>
                {#if share(review.cost.peak_rss_bytes, memory) !== null}
                    <meter min="0" max="1" low="0.6" high="0.85" optimum="0" value={share(review.cost.peak_rss_bytes, memory)}></meter>
                {/if}
            </dd>
        </div>
        <div>
            <dt>Disk</dt>
            <dd>
                {size(review.cost.store_bytes)}
                {#if free !== null}<span class="soft">of {size(free)} free</span>{/if}
                {#if share(review.cost.store_bytes, free) !== null}
                    <meter min="0" max="1" low="0.5" high="0.8" optimum="0" value={share(review.cost.store_bytes, free)}></meter>
                {/if}
            </dd>
        </div>
    </dl>

    <dl class="facts">
        <dt>Downloads first</dt>
        <dd>{downloads.length ? downloads.join(" · ") : "none: the data is on disk"}</dd>
        {#if review.downloads.files}<dt>From release</dt><dd>{size(review.downloads.bytes)} in {count(review.downloads.files, "file")}</dd>{/if}
        {#if review.added.length}<dt>Added</dt><dd>{list(review.added.map(titleOf))}</dd>{/if}
        <dt>Changes</dt><dd>{why || "No layer changes"}</dd>
        <dt>Work</dt><dd>Up to {count(review.bakes.length, "step")} to run · {review.reused.length} cached · {review.kept} outputs retained</dd>
        {#if retained.length}<dt>Retains outputs from</dt><dd>{named(retained, false)} · release {short(review.base ?? "")}</dd>{/if}
        {#each review.keep as kept (kept.layer)}
            <dt>Stays as baked</dt><dd>{titleOf(cardOf(kept.layer) ?? kept.layer)} · {kept.text}</dd>
        {/each}
        {#if review.cost.unknown.size.length || review.cost.unknown.peak.length}
            <dt>Unknowns</dt><dd class="stale">Some disk or memory estimates are missing.</dd>
        {/if}
        {#if gone.length}<dt>Leaves out</dt><dd>{named(gone, false)}</dd>{/if}
        {#if long.length}<dt>The long steps</dt><dd>{long.join(" · ")}</dd>{/if}
        {#if unknown.length || guessed.length}
            <dt>Guessed times</dt>
            <dd class="stale">
                {#if unknown.length}{capital(named(cards(unknown)))} never baked here: the time leaves {unknown.length === 1 ? "it" : "them"} out.{/if}
                {#if guessed.length}{capital(named(cards(guessed)))}: guessed from other options.{/if}
            </dd>
        {/if}
        {#if review.notes.length}
            <dt>Bakes without</dt>
            <dd>{#each review.notes as note (note.text)}<ReviewNote {note} region={review.settings.region} tone="stale" />{/each}</dd>
        {/if}
        {#if formats}
            <dt>Formats</dt>
            <dd class="stale">{formats} The publish asks about the riders' apps.</dd>
        {/if}
    </dl>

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
            <span class="soft">The bake continues when you close this page.</span>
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
    .lead {
        margin: 0;
        font-size: 17px;
    }
    .cost {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
        gap: 12px 24px;
        margin: 0;
    }
    .cost dt {
        color: var(--ink-soft);
        font-size: 13px;
    }
    .cost dd {
        margin: 0;
        font-weight: 600;
        font-variant-numeric: tabular-nums;
    }
    .cost dd span {
        font-weight: 400;
    }
    meter {
        display: block;
        width: 100%;
        height: 6px;
        margin-top: 6px;
    }
    .facts {
        display: grid;
        grid-template-columns: minmax(0, 10rem) minmax(0, 1fr);
        gap: 8px 20px;
        margin: 0;
    }
    .facts dt {
        font-weight: 650;
    }
    .facts dd {
        margin: 0;
    }
    .start {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 8px 16px;
    }
    @media (max-width: 640px) {
        .facts {
            grid-template-columns: minmax(0, 1fr);
            gap: 2px;
        }
        .facts dd {
            margin-bottom: 8px;
        }
    }
</style>
