<script lang="ts">
    import { CliQuery } from "../../lib/data/query.svelte";
    import { brief, date, facts, riders } from "../../lib/data/releases";
    import { short, type PublishReview, type RunList, type Target } from "../../lib/data/shapes";
    import Action from "./Action.svelte";
    import Failure from "./Failure.svelte";
    import PublishRun from "./PublishRun.svelte";

    // The publish of the release of this computer to production: the offer, its review in place, the
    // run with its phases, and a publish that failed. The button carries the review id, so what runs
    // is what the review showed.
    let { local, prod, runs, onchanged }: { local: Target | undefined; prod: Target; runs: CliQuery<RunList>; onchanged: () => void } = $props();

    const offer = $derived(prod.publish);
    const publishes = $derived(runs.output?.runs.filter((run) => run.args[0] === "publish" && run.args[1] === prod.target) ?? []);
    const live = $derived(publishes.find((run) => run.state === "running" || run.state === "starting") ?? null);
    // A publish copies the release that this computer served when it started: a run that started
    // after that release was baked is of it.
    const of = (run: { started: string } | null) => (run && local?.serving && local.serving.time < run.started ? local.release!.serving.id : null);
    // The newest publish, when it did not end well and is of the release on offer.
    const failed = $derived(!live && offer && publishes[0]?.state !== "ok" && of(publishes[0] ?? null) === offer ? publishes[0] : null);
    const locked = $derived(!!prod.lock_error || (!!prod.lock && !prod.lock.died));
    const serving = $derived(prod.release?.serving.id ?? null);
    const repairs = $derived(!!offer && offer === serving);

    // svelte-ignore state_referenced_locally
    const review = new CliQuery<PublishReview>(["publish", prod.target, "--dry-run"]);
    let reviewing = $state(false);
    function open() {
        reviewing = true;
        review.output = null;
        review.error = null;
        void review.refresh();
    }
</script>

{#if live}
    {#key live.id}<PublishRun run={live.id} listed={live.state} release={of(live)} {serving} onended={onchanged} />{/key}
{:else if reviewing}
    <div class="warn review" aria-labelledby="publish-review">
        {#if review.error}
            <h3 id="publish-review">Publish to production</h3>
            <Failure error={review.error} />
            <div><button type="button" onclick={() => (reviewing = false)}>Close</button></div>
        {:else if !review.output}
            <h3 id="publish-review">Publish to production</h3>
            <p class="soft">Reading what production lacks…</p>
        {:else}
            {@const r = review.output}
            {@const get = riders(r, local?.serving ?? null)}
            <h3 id="publish-review">Publish {short(r.release)} to production</h3>
            <dl class="facts">
                <dt>Riders get</dt>
                <dd>
                    {get.gets.join(" ")}
                    {#each get.loses as line (line)}<span class="missing">{line}</span>{/each}
                </dd>
                {#each facts(r) as fact (fact.label)}
                    <dt>{fact.label}</dt>
                    <dd class={fact.tone}>{fact.tone === "ready" ? "✓ " : ""}{fact.text}</dd>
                {/each}
                {#if r.refusals.length}
                    <dt>Refused</dt>
                    <dd class="missing">{r.refusals.join(" ")}</dd>
                {/if}
            </dl>
            <div class="title">
                <Action
                    primary
                    label="Publish {short(r.release)}"
                    args={[...r.args, "--yes"]}
                    disabled={!!r.refusals.length || locked}
                    ondone={() => {
                        reviewing = false;
                        onchanged();
                    }}
                    folded
                />
                <button type="button" onclick={() => (reviewing = false)}>Cancel</button>
                <span class="soft">review id <code>{r.id}</code></span>
            </div>
        {/if}
    </div>
{:else if prod.publish_blocked.length}
    <p class="stale">This local preview cannot be published. {prod.publish_blocked.join(" ")} <a href="#/bake">Review local contents</a></p>
{:else if offer && local?.serving}
    {#if failed}{#key failed.id}<PublishRun run={failed.id} listed={failed.state} release={offer} {serving} onended={() => {}} />{/key}{/if}
    <div class="newer">
        <div class="what">
            {#if repairs}
                <b>Production serves {short(offer)}, but files of it changed</b>
                <span class="soft">A publish writes the files that changed again.</span>
            {:else}
                <b>This computer serves {short(offer)}</b>
                <span class="soft">{brief(local.serving, prod.serving?.area ?? null)} · baked {date(local.serving.time)}</span>
            {/if}
        </div>
        <span class="grow"></span>
        <button type="button" class="primary" disabled={locked} onclick={open}>Publish {short(offer)}{repairs ? " again" : ""}…</button>
    </div>
{/if}

<style>
    .review {
        display: flex;
        flex-direction: column;
        gap: 12px;
        padding: 16px;
    }
    .facts {
        display: grid;
        grid-template-columns: max-content minmax(0, 1fr);
        gap: 8px 20px;
        margin: 0;
    }
    dt {
        font-weight: 650;
    }
    dd {
        margin: 0;
    }
    .newer {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 10px 14px;
        padding: 12px 14px;
        background: color-mix(in srgb, var(--amber) 9%, var(--panel));
        border: 1px solid color-mix(in srgb, var(--amber) 70%, transparent);
        border-radius: 8px;
    }
    .what {
        display: flex;
        flex-direction: column;
    }
    .newer .primary {
        align-self: center;
    }
    @media (max-width: 560px) {
        .facts {
            grid-template-columns: minmax(0, 1fr);
        }
    }
</style>
