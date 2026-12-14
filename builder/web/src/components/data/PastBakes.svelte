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
                        <td class="area">{run.region ? (run.region === "box" ? "A box" : nameOf(run.region, areas)) : "—"}</td>
                        <td>{count(run.parts.length, "part")}</td>
                        <td class="result {run.state}">{RESULT[run.state]}</td>
                        <td class="num took">{run.wall_ms === null ? "—" : span(run.wall_ms)}</td>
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
    @media (max-width: 640px) {
        table, tbody { display: block; }
        thead { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
        tbody tr {
            display: grid;
            grid-template-columns: 1fr 1fr auto;
            gap: 2px 10px;
            padding-block: 8px;
            border-top: 1px solid var(--parchment-3);
        }
        td { padding: 0; border: 0; font-size: 13px; overflow-wrap: anywhere; }
        td.area { grid-area: 1 / 1; font-weight: 650; }
        td.result { grid-area: 1 / 2; font-weight: 650; }
        td.took { grid-area: 1 / 3; }
        td[colspan] { grid-column: 1 / -1; }
    }
    .num {
        text-align: right;
    }
</style>
