<script lang="ts">
    import { onMount } from "svelte";
    import { nameOf, type Areas } from "../../lib/data/areas";
    import { CliQuery } from "../../lib/data/query.svelte";
    import { dataAt, dataHash } from "../../lib/data/screens";
    import type { RunList, Setup, Status } from "../../lib/data/shapes";
    import { keysOf, named, regionArgs, type RegionSources } from "../../lib/data/sources";
    import AreaField from "./AreaField.svelte";
    import DataArea from "./DataArea.svelte";
    import Failure from "./Failure.svelte";
    import SetupNotice from "./SetupNotice.svelte";

    // What is on disk of the sources that a bake of the chosen area reads, and what is missing, at
    // the road data day of Bake. The notice above says what this computer lacks to get the rest.
    let { hash, status, areas, runs }: { hash: string; status: Status | null; areas: CliQuery<Areas>; runs: CliQuery<RunList> } = $props();

    const area = $derived(dataAt(hash));
    const local = $derived(status?.targets.find((at) => at.target === "local"));
    const road = $derived(new URLSearchParams(hash.split("?")[1]).get("day") ?? local?.road_day ?? "");
    const region = $derived(area && road ? new CliQuery<RegionSources>(regionArgs(area, road)) : null);
    // A run that starts or ends changes what is on disk.
    const running = $derived(runs.output?.runs.filter((run) => run.state === "running" || run.state === "starting").map((run) => run.id).join() ?? "");
    $effect(() => {
        void running;
        void region?.refresh();
    });

    // `obc data setup` walks the store, so it runs when the screen opens and on Check again.
    const setup = new CliQuery<Setup>(["setup"]);
    onMount(() => void setup.refresh());
    const keys = $derived(
        region?.output
            ? keysOf(region.output).map(({ source, row }) => {
                  const waits = region.output!.sources.find((at) => at.source === row);
                  return { source, waits: waits ? named(waits) : row, prepared: waits?.for_region.need === "prepare" };
              })
            : [],
    );
    function changed() {
        void region?.refresh();
        void runs.refresh();
    }
</script>

<SetupNotice
    setup={setup.output}
    {keys}
    check={() => {
        void setup.refresh();
        void region?.refresh();
    }}
/>
{#if setup.error}<Failure error={setup.error} />{/if}

<div class="title">
    <h1>Sources</h1>
    <AreaField areas={areas.output} chosen={area} choose={(at) => (location.hash = dataHash(at))} />
</div>

{#if !area}
    <section class="card empty">
        <p class="soft">Choose an area: the table lists each source that its bake reads, and whether it is on disk.</p>
    </section>
{:else if region?.output}
    <DataArea region={region.output} focus={new URLSearchParams(hash.split("?")[1]).get("source")} {area} {road} runs={runs.output?.runs ?? []} {changed} />
{:else if region?.error}
    <Failure error={region.error} />
{:else}
    <p class="soft">Reading what a bake of {area.flag === "--box" ? "the box" : nameOf(area.value, areas.output)} reads…</p>
{/if}
{#if region?.output && region.error}<Failure error={region.error} />{/if}

<style>
    .empty {
        min-height: 220px;
        justify-content: center;
        align-items: center;
        text-align: center;
    }
</style>
