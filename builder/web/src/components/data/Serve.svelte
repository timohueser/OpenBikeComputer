<script lang="ts">
    import type { CliQuery } from "../../lib/data/query.svelte";
    import type { Listening, RunList } from "../../lib/data/shapes";
    import Action from "./Action.svelte";

    // `obc data serve local` as a run: Start starts it, Stop stops that run. The tune serves its
    // slots on ports of their own, so only a serve of this computer counts here.
    let { serve, runs }: { serve: Listening; runs: CliQuery<RunList> } = $props();

    const serving = $derived(
        runs.output?.runs.find((run) => run.args[0] === "serve" && run.args[1] === serve.target && (run.state === "starting" || run.state === "running")) ?? null,
    );
    const lines = $derived([{ app: "Address", how: serve.network ?? serve.url }, ...serve.links]);

    let copied = $state<string | null>(null);
    async function copy(text: string) {
        await navigator.clipboard?.writeText(text);
        copied = text;
    }
</script>

{#if serving}
    <div class="sub">
        <div class="title">
            <h3><span class="running" aria-hidden="true">●</span> The local server is on</h3>
            <span class="grow"></span>
            <Action label="Stop the local server" args={["runs", serving.id, "--stop"]} ondone={() => void runs.refresh()} folded />
        </div>
        <dl class="served-at">
            {#each lines as { app, how } (app)}
                <dt>{app}</dt>
                <dd><code>{how}</code></dd>
                <dd><button type="button" class="copy" aria-label="Copy the line of {app}" onclick={() => copy(how)}>{copied === how ? "Copied" : "Copy"}</button></dd>
            {/each}
        </dl>
        <p class="soft">The log of <a href="#/runs/{serving.id}">run {serving.id}</a> says when the services answer.</p>
    </div>
{:else}
    <div class="sub">
        <Action label="Start the local server" args={["serve", serve.target, "--detach"]} ondone={() => void runs.refresh()} folded />
        <p class="soft">Opens this release to the planner and the iPhone on your network.</p>
    </div>
{/if}

<style>
    .sub {
        display: flex;
        flex-direction: column;
        gap: 10px;
    }
    h3 {
        display: flex;
        align-items: center;
        gap: 8px;
    }
    .served-at {
        display: grid;
        grid-template-columns: max-content minmax(0, 1fr) auto;
        gap: 8px 12px;
        align-items: center;
        margin: 0;
    }
    dt {
        color: var(--ink-soft);
        font-size: 13px;
        font-weight: 650;
    }
    dd {
        margin: 0;
        min-width: 0;
    }
    dd code {
        display: block;
        padding: 6px 8px;
        background: var(--parchment);
        border-radius: 6px;
        overflow-wrap: anywhere;
    }
    @media (max-width: 560px) {
        .served-at {
            grid-template-columns: minmax(0, 1fr) auto;
        }
        dt {
            grid-column: 1 / -1;
        }
    }
</style>
