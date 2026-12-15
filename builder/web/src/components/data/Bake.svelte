<script lang="ts">
    import { tick } from "svelte";
    import { nameOf, type Area, type Areas } from "../../lib/data/areas";
    import type { CliQuery } from "../../lib/data/query.svelte";
    import { cardOf, named } from "../../lib/data/contents";
    import { day, heldText } from "../../lib/data/releases";
    import { bakeAt, bakeHash, dataHash, type BakeRoute } from "../../lib/data/screens";
    import { short, when, type RunSummary, type Started, type Status, type Target } from "../../lib/data/shapes";
    import Action from "./Action.svelte";
    import BakeArea from "./BakeArea.svelte";
    import BakeContents from "./BakeContents.svelte";
    import BakeProgress from "./BakeProgress.svelte";
    import BakeReview from "./BakeReview.svelte";
    import Failure from "./Failure.svelte";
    import PastBakes from "./PastBakes.svelte";

    let { hash, status, areas, runs = [], changed }: {
        hash: string; status: Status | null; areas: CliQuery<Areas>; runs?: RunSummary[]; changed?: () => void;
    } = $props();

    const route = $derived(bakeAt(hash));
    const local = $derived(status?.targets.find((at) => at.target === "local"));
    const prod = $derived(status?.targets.find((at) => at.target === "prod"));
    const due = $derived([...new Set(local?.layers?.filter((item) => item.state === "stale").flatMap((item) => cardOf(item.layer) ?? []) ?? [])]);
    const current = $derived.by((): Area | null => {
        const id = local?.serving?.region;
        const box = local?.area?.boxes[0];
        if (id === "box" && box) return { flag: "--box", value: [box.west, box.south, box.east, box.north].join(",") };
        return id ? { flag: "--region", value: id } : null;
    });
    const latest = $derived(runs.find((r) => r.target === "local" && r.args[0] === "update" && !r.args.includes("--dry-run")));
    const active = $derived(latest && ["starting", "running"].includes(latest.state) ? latest.id : null);
    const interrupted = $derived(latest && !latest.switched.length && ["stopped", "failed"].includes(latest.state) ? latest.id : null);
    const landing = $derived(!hash.includes("?"));
    const shown = $derived(route.run ?? active ?? (landing ? interrupted : null));
    const area = $derived(route.area ?? (route.only ? current : null));
    const areaName = $derived(area?.flag === "--region" ? nameOf(area.value, areas.output) : "Selected box");
    const go = (next: Partial<BakeRoute>) => (location.hash = bakeHash({ ...route, ...next }));
    const planned = (result: Started) => go({ plan: result.run, run: null });
    let changing = $state(false);
    async function choose(area: Area) {
        changing = false;
        go({ area });
        await tick();
        document.getElementById("contents")?.focus();
    }
</script>

{#snippet coverage(target: Target | undefined, label: string)}
    <div>
        <h2>{label} · {target?.serving?.area ?? (target?.error ? "Unavailable" : target ? "None yet" : "Unknown")}</h2>
        {#if target?.release && target.serving}
            <p>{heldText(target.serving)}</p>
            <p class="soft">Release {short(target.release.serving.id)} · since {when(target.release.serving.since)}</p>
        {/if}
        {#if target?.error}<p class="missing">{target.error} {target.fix}</p>{/if}
        {#if target?.drift.length}<p class="missing">Files differ from this release. <a href="#/releases">Check releases</a></p>{/if}
    </div>
{/snippet}

<div class="title">
    <h1>Bake</h1>
    <span class="soft">{active ? "In progress" : shown && interrupted ? "Needs attention" : "Local candidate"}</span>
    <span class="grow"></span>
    <a href="#/releases">{prod?.publish ? "Review publication" : "Releases"}{prod?.release?.rollback ? " and rollback" : ""}</a>
</div>
{#if areas.error}<Failure error={areas.error} />{/if}
{#if status}
    <section class="card coverage" aria-label="Current coverage">
        {@render coverage(local, "Local")}
        {@render coverage(prod, "Published")}
    </section>
{/if}

{#if !status}
    <p>Reading releases…</p>
{:else if !local}
    <p class="missing">No local folder is configured.</p>
{:else if shown}
    {#key shown}
        <BakeProgress run={shown} plan={route.plan} {status} areas={areas.output} {planned} {changed} />
    {/key}
    {#if !active}<div class="title"><a href="#/bake?new">Choose another bake</a><a href="#/releases">Check releases and locks</a></div>{/if}
{:else if local.lock_error || (local.lock && !local.lock.died)}
    <p class="stale">{local.lock_error ?? local.next} <a href="#/releases">Check the local lock</a></p>
{:else if route.plan}
    <section class="card review">
        {#key route.plan}
            <BakeReview plan={route.plan} back={() => go({ plan: null })} target={local} published={prod?.serving?.area ?? null}
                memory={status.machine.memory_bytes} free={status.machine.store_free_bytes}
                started={(run) => go({ run })} {planned} />
        {/key}
    </section>
{:else if landing && current && local.serving}
    <section class="card">
        <div class="title">
            <h2>Update {local.serving.area}</h2>
            <span class="grow"></span>
            <div class="title">
                <a href={bakeHash({ area: current })}>Review or change contents</a>
                <a href="#/bake?new">Change coverage</a>
            </div>
        </div>
        {#if prod?.publish_blocked.length}<p class="stale">Local preview only. {prod.publish_blocked[0]}</p>{/if}
        {#if local.blocked.length}
            <p class="stale">{local.blocked[0].reason} <a href={dataHash(current)}>Check sources</a></p>
        {/if}
        {#each local.actions as action (action.name)}
            {@const roads = action.name === "roads"}
            {@const label = roads ? "road update" : action.name === "terrain" ? "terrain" : action.name === "stale" ? "pending changes" : "TrailView"}
            <div class="update">
                <div>
                    {#if roads}
                        <h3>Roads · {day(local.road_day, true, "long")}</h3>
                        <p class="soft">Road changes alone leave terrain and TrailView as baked.</p>
                    {:else if action.name === "stale"}
                        <h3>Pending changes</h3>
                        <p class="soft">{due.length ? `Updates due for ${named(due, false)}.` : "Check changes to this release."}</p>
                    {:else}
                        <h3>{action.name === "terrain" ? "Terrain" : "TrailView"}</h3>
                        <p class="soft">Catch up {action.name === "terrain" ? "coastlines and peak corrections" : "features and ground"} to the roads served locally.</p>
                    {/if}
                </div>
                <Action label={`Review ${label}`} args={action.args} primary={roads} folded ondone={planned} />
            </div>
        {/each}
        <p class="soft">Reviews may download inputs and show other work due. Baking changes only this computer.</p>
        <details>
            <summary>National heights and routing</summary>
            <p><a href="{dataHash(current)}&source=terrain">Prepare national heights</a> separately. Changing elevation inputs can rebuild routing for the entire region.</p>
        </details>
    </section>
{:else if !area || changing}
    <section class="card">
        <h2>Choose an area</h2>
        <BakeArea areas={areas.output} chosen={area}
            current={current && local.serving ? { area: current, detail: heldText(local.serving) } : null}
            served={local.area?.boxes ?? []} serving={local.serving?.area ?? null} {choose} />
    </section>
{:else}
    <section class="card">
        <div class="title">
            <h2 id="contents" tabindex="-1">{areaName} · Contents</h2>
            {#if !route.only}<button type="button" onclick={() => (changing = true)}>Change area</button>{/if}
        </div>
        <BakeContents {area} {route} {local} {go} {planned} />
    </section>
{/if}

{#if runs.length}<PastBakes {runs} areas={areas.output} />{/if}

<style>
    .review { gap: 16px; }
    .card:not(.coverage) h2 { font-size: 20px; line-height: 26px; }
    .update h3 { font-size: 16px; }
    .update :global(.action > button) { min-width: 154px; }
    summary { padding-block: 4px; }
    .coverage {
        display: grid;
        grid-template-columns: repeat(2, minmax(0, 1fr));
        gap: 12px;
        padding-block: 12px;
        font-size: 13px;
    }
    .coverage h2 { font-size: 15px; }
    .coverage p { margin-top: 3px; }
    .coverage p:not(.missing) { color: var(--ink-soft); }
    .coverage p.soft { font-size: 12px; }
    .update p { margin-top: 4px; }
    @media (min-width: 701px) {
        .coverage > div + div {
            border-left: 1px solid var(--parchment-3);
            padding-left: 20px;
        }
    }
    .update {
        display: flex;
        flex-wrap: wrap;
        justify-content: space-between;
        align-items: center;
        gap: 12px;
        padding-block: 12px;
        border-bottom: 1px solid var(--parchment-3);
    }
    @media (max-width: 700px) {
        .coverage { grid-template-columns: 1fr; }
    }
</style>
