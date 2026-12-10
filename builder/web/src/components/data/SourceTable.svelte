<script lang="ts">
    import { contentsOf, CONTENTS, named } from "../../lib/data/contents";
    import { capital, count, size, when, type RunSummary } from "../../lib/data/shapes";
    import { about, getsOf, modelsOf, referenceOf, rowsOf, startable, stoppedIn, versionText, type GetReview, type RegionSource, type RegionSources, type SourceState } from "../../lib/data/sources";
    import Action from "./Action.svelte";

    // Each source that a bake of the area reads, what runs and what is missing first, with one action:
    // Fetch or Prepare what is missing, Resume what stopped, Stop what runs.
    let {
        region,
        review,
        runs,
        open,
        changed,
    }: {
        region: RegionSources;
        /** The review of the get of every source that can start: the size and time of each. */
        review: GetReview | null;
        runs: RunSummary[];
        /** Review a get of these sources. */
        open: (ids: string[]) => void;
        changed: () => void;
    } = $props();

    const STATES: Record<SourceState, string> = { on_disk: "On disk", missing: "Missing", running: "Running" };
    const FILTERS = ["All", "Missing", "Running", "On disk"] as const;
    let filter = $state<(typeof FILTERS)[number]>("All");
    const rows = $derived(rowsOf(region));
    const counted = (name: (typeof FILTERS)[number]) => (name === "All" ? rows.length : rows.filter((row) => STATES[row.state] === name).length);
    const shown = $derived(filter === "All" ? rows : rows.filter((row) => STATES[row.state] === filter));
    const blocked = (row: RegionSource) => row.state === "missing" && row.for_region.need !== "unknown" && !startable(region, row);

    const work = (row: RegionSource) => review?.work.find((at) => at.source === row.source) ?? null;
    function forText(row: RegionSource): string {
        const ids = contentsOf(region, row);
        return ids.length === CONTENTS.length ? "All contents" : ids.length ? capital(named(ids, false)) : "—";
    }
    function sizeText(row: RegionSource): string {
        const need = row.for_region;
        if (row.state === "on_disk") return need.held_bytes ? size(need.held_bytes) : "—";
        const cost = work(row)?.prepare?.cost;
        if (cost) return [`downloads ${size(cost.store_bytes)}`, ...(cost.archive_bytes !== null ? [`keeps ${size(cost.archive_bytes)}`] : [])].join(", ");
        if (need.need !== "download") return "—";
        if (!need.unknown_requests) return `${size(need.download_bytes)} to get`;
        const unknown = need.unknown_requests === need.requests - need.held_requests ? "size unknown" : `and ${count(need.unknown_requests, "fetch")} of unknown size`;
        return need.download_bytes ? `${size(need.download_bytes)} ${unknown}` : unknown;
    }
    /** What the row says under its id: the run that gets it, with what its Stop stops; why its
     *  last run stopped; why its need is unknown; the national models that it reads; or that a
     *  bake fetches it too. */
    function line(row: RegionSource): { text: string; tone: string; log?: string } | null {
        if (row.state === "running" && row.run) {
            const run = runs.find((at) => at.id === row.run);
            const gets = run ? getsOf(run.args).length : 0;
            return { text: gets > 1 ? `One run gets ${gets} sources: Stop stops all of them.` : "", tone: "soft", log: row.run };
        }
        const stopped = row.state === "missing" ? stoppedIn(row.source, runs) : null;
        if (stopped) {
            const verb = stopped.state === "stopped" ? "Stopped" : "Failed";
            const ended = stopped.wall_ms === null ? null : new Date(Date.parse(stopped.started) + stopped.wall_ms).toISOString();
            const how = ended ? `${verb} on ${when(ended)}` : `${verb}, started on ${when(stopped.started)}`;
            return { text: `${how}${stopped.error ? `: ${stopped.error.message}` : ""}.`, tone: "stale", log: stopped.id };
        }
        if (row.why) return { text: `Not known yet: ${row.why}`, tone: "stale" };
        const models = modelsOf(region, row.source);
        if (models.length) return { text: count(models.length, referenceOf(row.source)?.models?.noun ?? "model"), tone: "soft" };
        if (row.state === "missing" && row.for_region.need === "download") return { text: "A bake fetches it too, when it is missing.", tone: "soft" };
        return null;
    }
</script>

<section class="card" aria-labelledby="sources-of">
    <div class="head">
        <h2 id="sources-of">Sources of {region.name}</h2>
        <span class="grow"></span>
        <div class="segmented" role="group" aria-label="Show">
            {#each FILTERS as name (name)}
                <button type="button" aria-pressed={filter === name} onclick={() => (filter = name)}>{name}<b>{counted(name)}</b></button>
            {/each}
        </div>
    </div>
    <table>
        <thead>
            <tr><th>Source</th><th>For</th><th class="num">Version</th><th>State</th><th class="num">Size</th><th><span class="visually-hidden">Action</span></th></tr>
        </thead>
        <tbody>
            {#each shown as row (row.source)}
                {@const said = line(row)}
                {@const time = work(row)?.prepare?.cost.wall_ms}
                <tr>
                    <td class="source">
                        <b>{row.use ?? row.source}</b>
                        <span class="id">{row.source}</span>
                        {#if said}<span class="note {said.tone}">{said.text}{#if said.log}{said.text ? " " : ""}<a href="#/runs/{said.log}">Log</a>{/if}</span>{/if}
                    </td>
                    <td class="for">{forText(row)}</td>
                    <td class="num version">{row.for_region.need === "prepare" ? "—" : versionText(row.for_region.version)}</td>
                    <td class="state"><span class="pill" data-state={row.state}>{STATES[row.state]}</span></td>
                    <td class="num size" class:soft={row.state !== "on_disk"}>{sizeText(row)}</td>
                    <td class="act">
                        {#if row.state === "running" && row.run}
                            <Action label="Stop" args={["runs", row.run, "--stop"]} folded ondone={changed} />
                        {:else if blocked(row)}
                            <span class="missing note">Needs its access key: see above</span>
                        {:else if startable(region, row)}
                            <span class="buttons">
                                <button type="button" onclick={() => open([row.source])}>{stoppedIn(row.source, runs) ? "Resume" : row.for_region.need === "prepare" ? "Prepare" : "Fetch"}</button>
                                {#if time}<span class="soft">{about(time)}</span>{/if}
                            </span>
                        {/if}
                    </td>
                </tr>
            {/each}
        </tbody>
    </table>
    {#if filter !== "All"}<p class="soft">{rows.length - shown.length} more under All.</p>{/if}
</section>

<style>
    .head {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 8px 16px;
        margin-bottom: 4px;
    }
    .segmented b {
        margin-left: 6px;
        font-weight: 650;
        font-variant-numeric: tabular-nums;
    }
    td .id {
        display: block;
        font-family: var(--mono);
        font-size: 12px;
        color: var(--ink-soft);
    }
    .note {
        display: block;
        margin-top: 2px;
        font-size: 13px;
        line-height: 18px;
    }
    .num {
        text-align: right;
        white-space: nowrap;
    }
    .act {
        width: 210px;
    }
    .buttons {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 4px 10px;
    }
    .pill {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        padding: 0 9px;
        border: 1px solid color-mix(in srgb, var(--tone) 45%, transparent);
        border-radius: 999px;
        background: color-mix(in srgb, var(--tone) 12%, var(--panel));
        color: var(--tone);
        font-size: 12px;
        line-height: 20px;
        font-weight: 650;
        white-space: nowrap;
    }
    .pill[data-state="on_disk"] {
        --tone: var(--ready);
    }
    .pill[data-state="missing"] {
        --tone: var(--missing);
        border-style: dashed;
    }
    .pill[data-state="running"] {
        --tone: var(--running);
    }
    .pill[data-state="running"]::before {
        content: "";
        width: 7px;
        height: 7px;
        border-radius: 50%;
        background: currentColor;
    }
    @media (max-width: 760px) {
        .segmented {
            width: 100%;
        }
        .segmented button {
            flex: 1;
            padding: 0 6px;
        }
        thead {
            display: none;
        }
        tr {
            display: grid;
            grid-template-columns: minmax(0, 1fr) auto;
            gap: 4px 12px;
            padding: 10px 0;
            border-bottom: 1px solid var(--line);
        }
        td {
            padding: 0;
            border: 0;
        }
        .source {
            grid-column: 1;
        }
        .state {
            grid-column: 2;
            grid-row: 1;
        }
        :is(.for, .version, .size, .act) {
            grid-column: 1 / -1;
            width: auto;
            text-align: left;
            white-space: normal;
        }
        .version:not(:empty)::before {
            content: "Version ";
            color: var(--ink-soft);
        }
    }
</style>
