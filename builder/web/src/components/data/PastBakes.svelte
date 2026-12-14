<script lang="ts">
    import { nameOf, type Areas } from "../../lib/data/areas";
    import { count, short, span, when, type RunSummary } from "../../lib/data/shapes";

    // The bakes of this computer, newest first: what each baked, how it ended, and the release that it
    // made. A row opens its run. The list of runs gives each figure; no run is read on its own.
    let { runs, areas }: { runs: RunSummary[]; areas: Areas | null } = $props();

    const bakes = $derived(runs.filter((run) => run.state !== "running" && run.state !== "starting" && run.args[0] === "update" && run.target === "local" && !run.args.includes("--dry-run")));
    const RESULT: Record<RunSummary["state"], string> = { starting: "Starting", running: "Running", ok: "Done", failed: "Failed", stopped: "Stopped" };

</script>

<section class="card" aria-labelledby="past-bakes">
    <h2 id="past-bakes">Past bakes</h2>
    <div class="table">
        <table>
            <thead>
                <tr><th>Started</th><th>Area</th><th>Contents</th><th>Result</th><th class="num">Took</th><th class="num">Release</th></tr>
            </thead>
            <tbody>
                {#each bakes as run (run.id)}
                    <tr>
                        <td><a href="#/runs/{run.id}">{when(run.started)}</a></td>
                        <td>{run.region ? (run.region === "box" ? "A box" : nameOf(run.region, areas)) : "—"}</td>
                        <td>{count(run.parts.length, "part")}</td>
                        <td class={run.state}>{RESULT[run.state]}</td>
                        <td class="num">{run.wall_ms === null ? "—" : span(run.wall_ms)}</td>
                        <td class="num"><code>{run.switched.length ? short(run.switched.at(-1)!) : "—"}</code></td>
                    </tr>
                {:else}
                    <tr><td colspan="6" class="soft">No bake yet.</td></tr>
                {/each}
            </tbody>
        </table>
    </div>
</section>

<style>
    /* On a phone the table scrolls rather than break its words. */
    table {
        overflow-wrap: normal;
    }
    .num {
        text-align: right;
    }
</style>
