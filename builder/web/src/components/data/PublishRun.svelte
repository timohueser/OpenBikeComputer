<script lang="ts">
    import { onMount } from "svelte";
    import { CliQuery } from "../../lib/data/query.svelte";
    import { MARK, short, type Phase, type RunState, type RunView } from "../../lib/data/shapes";
    import Action from "./Action.svelte";

    // A publish run: its phases while it runs, with Stop; its error once it failed or stopped.
    // `listed` is its state in the list of runs, until the run itself answers; `release` is `null` when
    // the release that it copies is not known.
    let {
        run,
        listed,
        release,
        serving,
        onended,
    }: { run: string; listed: RunState; release: string | null; serving: string | null; onended: () => void } = $props();

    const STEPS: [Phase, string][] = [
        ["verify", "Check"],
        ["upload", "Upload"],
        ["router-ready", "Planner server ready"],
        ["switch", "Switch"],
    ];
    // svelte-ignore state_referenced_locally
    const view = new CliQuery<RunView>(["runs", run]);
    const live = $derived(["running", "starting"].includes(view.output?.state ?? listed));
    // A run that ended before this view is read once, and tells nobody.
    // svelte-ignore state_referenced_locally
    let told = !live;
    let stop = () => {};
    onMount(() => {
        if (told) void view.refresh();
        else stop = view.poll(3_000);
        return () => stop();
    });
    $effect(() => {
        if (live || told) return;
        told = true;
        stop();
        onended();
    });
    const entered = $derived(view.output?.phases ?? []);
    const now = $derived(entered.at(-1));
    // After the switch, riders have the release; the run deletes the oldest kept one.
    const switched = $derived(entered.some((at) => at.phase === "switch" && at.state === "ok"));
    const named = $derived(release ? ` ${short(release)}` : "");
    let asking = $state(false);
</script>

{#if live}
    <div class="sub" aria-live="polite">
        <div class="title">
            <h3>{switched ? `Published${named}` : `Publishing${named}`}</h3>
            {#if now?.waiting}<span class="soft">{now.waiting}</span>{/if}
            <span class="grow"></span>
            {#if !asking}<button type="button" class="danger" onclick={() => (asking = true)}>Stop…</button>{/if}
        </div>
        {#if asking}
            <div class="warn ask">
                <p>
                    <b>Stop the publish?</b>
                    {switched
                        ? "Riders keep the release that it published; only the deletion of the oldest kept release stops."
                        : `${serving ? `Riders keep ${short(serving)}.` : "Production keeps serving nothing."} What it uploaded stays for the next publish.`}
                </p>
                <div class="title">
                    <Action label="Stop the publish" args={["runs", run, "--stop"]} ondone={() => (asking = false)} folded />
                    <button type="button" onclick={() => (asking = false)}>Cancel</button>
                </div>
            </div>
        {/if}
        <ol class="steps" aria-label="Phases">
            {#each STEPS as [phase, label] (phase)}
                {@const at = entered.find((entry) => entry.phase === phase)?.state}
                <li class={at ?? "waits"}><span aria-hidden="true">{at ? MARK[at] : "○"}</span> {label}<span class="visually-hidden">: {at ?? "waits"}</span></li>
            {/each}
        </ol>
        <p class="soft">
            {switched ? `Riders have${named || " it"}; the publish deletes the oldest kept release.` : serving ? `Riders keep ${short(serving)} until the switch.` : "Riders get it at the switch."}
        </p>
    </div>
{:else if view.output && view.output.state !== "ok"}
    {@const error = view.output.error}
    <p class="missing">
        {`The publish${named} ${view.output.state === "stopped" ? "stopped" : "failed"}${error ? `: ${error.message}` : ""}.`}
        <a href="#/runs/{run}">Open the run</a>
    </p>
{/if}

<style>
    .sub {
        display: flex;
        flex-direction: column;
        gap: 10px;
        padding-top: 14px;
        border-top: 1px solid var(--line);
    }
    .ask {
        display: flex;
        flex-direction: column;
        gap: 8px;
        padding: 12px 14px;
    }
    .steps {
        display: flex;
        flex-wrap: wrap;
        gap: 6px 20px;
        margin: 0;
        padding: 0;
        list-style: none;
    }
    .waits {
        color: var(--ink-soft);
    }
</style>
