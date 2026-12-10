<script lang="ts">
    import { command } from "../../lib/data/cli";
    import type { CliQuery } from "../../lib/data/query.svelte";
    import { clock, MARK, size, span, title, type RunList, type Status } from "../../lib/data/shapes";
    import Failure from "./Failure.svelte";
    import Run from "./Run.svelte";

    // The list of runs of this machine, or one run.
    let { id, runs, status }: { id: string | null; runs: CliQuery<RunList>; status: CliQuery<Status> } = $props();
</script>

{#if id && (status.output || status.error)}
    {#key id}<Run {id} status={status.output} />{/key}
{:else if !id}
    <h1>Runs</h1>
    <p class="soft">The runs of this machine, newest first. In a terminal: <code>{command(["runs"])}</code></p>
    {#if runs.error}<Failure error={runs.error} />{/if}
    {#if runs.output}
        <div class="table">
            <table>
                <thead>
                    <tr><th>Run</th><th>Command</th><th>State</th><th>Started</th><th>Took</th><th>Fetched</th><th>Built</th></tr>
                </thead>
                <tbody>
                    {#each runs.output.runs as run (run.id)}
                        <tr>
                            <td><a href="#/runs/{run.id}">{run.id}</a></td>
                            <td>{title(run.args)}</td>
                            <td class={run.state}>{MARK[run.state]} {run.state}</td>
                            <td>{clock(run.started)}</td>
                            <td>{run.wall_ms === null ? "—" : span(run.wall_ms)}</td>
                            <td>{size(run.bytes_fetched)}</td>
                            <td>{size(run.bytes_built)}</td>
                        </tr>
                    {:else}
                        <tr><td colspan="7" class="soft">No run yet.</td></tr>
                    {/each}
                </tbody>
            </table>
        </div>
    {/if}
{/if}

<style>
    .table {
        background: var(--panel);
        border: 1px solid var(--parchment-3);
        border-radius: 12px;
    }
    table {
        white-space: nowrap;
    }
    th,
    td {
        padding: 10px 16px;
    }
    td:first-child {
        font-family: var(--mono);
        font-size: 13px;
    }
</style>
