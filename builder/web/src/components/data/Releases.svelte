<script lang="ts">
    import type { Snippet } from "svelte";
    import { command } from "../../lib/data/cli";
    import type { CliQuery } from "../../lib/data/query.svelte";
    import { brief, contentsText, roadDays, day, rolledBack } from "../../lib/data/releases";
    import { failure, short, when, type RunList, type Status, type Target } from "../../lib/data/shapes";
    import Action from "./Action.svelte";
    import Failure from "./Failure.svelte";
    import Publish from "./Publish.svelte";
    import Serve from "./Serve.svelte";

    // This computer and production: the release that each serves and keeps for roll back, the local
    // server, and the publish of the release of this computer. Production is the one place where a
    // click reaches riders at once, so its roll back asks once, in place.
    let { status, runs }: { status: CliQuery<Status>; runs: CliQuery<RunList> } = $props();

    const local = $derived(status.output?.targets.find((at) => at.target === "local"));
    const prod = $derived(status.output?.targets.find((at) => at.target === "prod"));
    let asking = $state(false);
    function changed() {
        asking = false;
        void status.refresh();
        void runs.refresh();
    }
    // A run holds the lock: a roll back is refused until it ends.
    const busy = (target: Target) => !!target.lock_error || (!!target.lock && !target.lock.died);
    const back = (target: Target) => rolledBack(target, runs.output?.runs);
    const verb = (target: Target) => (back(target) ? "Return to" : "Roll back to");
    // A publish shows its own progress.
    const publishes = (run: string) => runs.output?.runs.find((at) => at.id === run)?.args[0] === "publish";
</script>

{#snippet serves(target: Target, said: string)}
    {@const error = failure(target)}
    {#if error}<Failure {error} />{/if}
    {#if target.lock_error}<p class="missing">The lock cannot be read: {target.lock_error}</p>{/if}
    {#if target.lock?.died}
        <p class="missing">Run {target.lock.run} ended without freeing the lock. The next run takes it over. <a href="#/runs/{target.lock.run}">Open the run</a></p>
    {:else if target.lock?.ended}
        <p class="missing">
            Run {target.lock.run} ended without freeing the lock. Free it in a terminal: <code>{command(["unlock", target.target])}</code>
            <a href="#/runs/{target.lock.run}">Open the run</a>
        </p>
    {:else if target.lock && !publishes(target.lock.run)}
        <p class="running">
            Run {target.lock.run} changes it now; {target.kind === "r2" ? "a publish or a roll back" : "a roll back"} can start when it ends.
            <a href="#/runs/{target.lock.run}">Follow it</a>
        </p>
    {/if}
    {#if target.drift.length && target.release}
        <p class="missing">{target.drift.join(", ")} hold other bytes than release {short(target.release.serving.id)}.</p>
    {/if}
    {#if target.release && target.serving}
        <div class="serving">
            <span class="label">{target.kind === "r2" ? "Published" : "Local candidate"}</span>
            <div class="line"><span class="release">{short(target.release.serving.id)}</span><span>{contentsText(target.serving)}</span></div>
            <span class="soft">{said}</span>
        </div>
    {:else if !error}
        <p class="soft">Serves nothing yet.</p>
    {/if}
{/snippet}

{#snippet line(target: Target, id: string, button: Snippet)}
    <div class="before">
        <span class="label">Kept for roll back</span>
        <code>{short(id)}</code>
        <span class="soft">{target.rollback ? brief(target.rollback, target.serving?.area ?? null) : ""}</span>
        <span class="grow"></span>
        {@render button()}
    </div>
{/snippet}

<div class="title"><h1>Releases</h1></div>

<div class="targets">
    <section class="card" aria-labelledby="local">
        <div class="title"><h2 id="local">This computer</h2><span class="soft">a folder on this computer</span></div>
        {#if !local}
            <p class="soft">{status.output ? "data/targets.toml has no target local." : "Reading this computer…"}</p>
        {:else}
            {@render serves(local, local.serving ? `baked ${when(local.serving.time)}` : "")}
            {#if !local.release}<a class="primary" href="#/bake">Bake on this computer…</a>{/if}
            {#if local.release && local.serve}<Serve serve={local.serve} {runs} />{/if}
            {#if local.release?.rollback}
                {@const kept = local.release.rollback.id}
                {#snippet button()}
                    <Action label="{verb(local!)} {short(kept)}" args={["rollback", "local", "--expect", kept]} disabled={busy(local!)} ondone={changed} folded />
                {/snippet}
                {@render line(local, kept, button)}
            {/if}
        {/if}
    </section>

    <section class="card" aria-labelledby="prod">
        <div class="title"><h2 id="prod">Production</h2><span class="soft">the bucket that riders read</span></div>
        {#if !prod}
            <p class="soft">{status.output ? "data/targets.toml has no target prod." : "Reading production…"}</p>
        {:else}
            {@const since = prod.release ? when(prod.release.serving.since) : ""}
            {@render serves(prod, back(prod) ? `since ${since} · rolled back` : `published ${since}`)}
            {#if back(prod) && prod.release?.rollback}
                <p class="soft">Rolled back from {short(prod.release.rollback.id)} on {since}. The next bake is offered here.</p>
            {/if}
            <Publish {local} {prod} {runs} onchanged={changed} />
            {#if prod.release?.rollback && prod.release.serving}
                {@const kept = prod.release.rollback.id}
                {@const serving = prod.release.serving.id}
                {#if asking}
                    {@const road = prod.rollback ? roadDays(prod.rollback).road : null}
                    <div class="warn ask">
                        <p>
                            <b>{back(prod) ? "Return" : "Roll back"} production to {short(kept)}?</b>
                            Riders get {road ? `the road data of ${day(road, false)}` : short(kept)} again within a minute. {short(serving)} becomes the release
                            before it, so a second roll back undoes this. Nothing is deleted.
                            {#if prod.rollback}Coverage returns to {prod.rollback.area}.{/if}
                        </p>
                        <div class="title">
                            <Action primary label="{verb(prod)} {short(kept)}" args={["rollback", "prod", "--expect", kept, "--yes"]} ondone={changed} folded />
                            <button type="button" onclick={() => (asking = false)}>Cancel</button>
                        </div>
                    </div>
                {:else}
                    {#snippet button()}
                        <button type="button" disabled={busy(prod!)} onclick={() => (asking = true)}>{verb(prod!)} {short(kept)}</button>
                    {/snippet}
                    {@render line(prod, kept, button)}
                {/if}
            {/if}
        {/if}
    </section>
</div>

<style>
    .targets {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(min(100%, 460px), 1fr));
        gap: 16px;
        align-items: start;
    }
    .targets .card {
        gap: 14px;
    }
    .serving {
        display: flex;
        flex-direction: column;
        gap: 4px;
        padding: 14px 16px;
        background: var(--parchment);
        border-radius: 8px;
    }
    .line {
        display: flex;
        flex-wrap: wrap;
        align-items: baseline;
        gap: 4px 12px;
    }
    .release {
        font: 700 22px/28px var(--mono);
    }
    .label {
        color: var(--ink-soft);
        font-size: 12px;
        font-weight: 650;
    }
    .before {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 8px 12px;
        padding-top: 12px;
        border-top: 1px solid var(--line);
    }
    .before code {
        font-weight: 700;
    }
    .ask {
        display: flex;
        flex-direction: column;
        gap: 10px;
        padding: 14px 16px;
    }
</style>
