<script lang="ts">
    import { nameOf, type Areas } from "../../lib/data/areas";
    import { cardsOf, CONTENTS, titleOf } from "../../lib/data/contents";
    import { contentOf, day } from "../../lib/data/releases";
    import { refreshOf } from "../../lib/data/screens";
    import { count, list, short, span, when, type RunSummary } from "../../lib/data/shapes";

    // The bakes of this computer, newest first: what each baked, how it ended, and the release that it
    // made. A row opens its run. The list of runs gives each figure; no run is read on its own.
    let { runs, areas }: { runs: RunSummary[]; areas: Areas | null } = $props();

    const bakes = $derived(runs.filter((run) => run.args[0] === "update" && run.target === "local" && !run.args.includes("--dry-run")));
    const RESULT: Record<RunSummary["state"], string> = { starting: "Starting", running: "Running", ok: "Done", failed: "Failed", stopped: "Stopped" };

    function contents(run: RunSummary): string {
        const at = run.args.indexOf("--only");
        if (at >= 0) return list([...new Set(run.args[at + 1].split(",").map((layer) => contentOf(layer) ?? layer))]);
        const refresh = run.args.indexOf("--refresh");
        if (refresh >= 0) return run.args[refresh + 1] === "trailview" ? "Refresh TrailView" : "Refresh terrain";
        const road = refreshOf(run.args);
        if (road) return `New road data (${day(road, false)})`;
        const cards = cardsOf(run.parts);
        if (cards.length === 1) return titleOf(cards[0]);
        return cards.length === CONTENTS.length ? `All ${cards.length} contents` : count(cards.length, "content");
    }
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
                        <td>{contents(run)}</td>
                        <td class={run.state}>{RESULT[run.state]}{run.state === "failed" && run.error ? `: ${run.error.message}` : ""}</td>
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
