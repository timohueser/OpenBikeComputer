<script lang="ts">
    import type { Area } from "../../lib/data/areas";
    import { CliQuery } from "../../lib/data/query.svelte";
    import { bakeHash } from "../../lib/data/screens";
    import { count, list, size, type RunSummary } from "../../lib/data/shapes";
    import { about, getArgs, keysOf, named, rowsOf, startable, type GetReview, type RegionSources } from "../../lib/data/sources";
    import Icon from "../../lib/ui/Icon.svelte";
    import GetCard from "./GetCard.svelte";
    import SourceTable from "./SourceTable.svelte";

    // The sources of one area: a line of what is on disk and missing, Get the N missing, and the table.
    let {
        region,
        focus,
        area,
        road,
        runs,
        changed,
    }: { focus: string | null; region: RegionSources; area: Area; road: string; runs: RunSummary[]; changed: () => void } = $props();

    const rows = $derived(rowsOf(region));
    const disk = $derived(rows.filter((row) => row.state === "on_disk"));
    const missing = $derived(rows.filter((row) => row.state === "missing"));
    const running = $derived(rows.filter((row) => row.state === "running"));
    const ready = $derived(missing.filter((row) => startable(region, row)));
    const waiting = $derived(
        missing.filter((row) => row.for_region.need !== "unknown" && keysOf(region).some((key) => key.row === row.source)).map(named),
    );

    // The review of every source that can start gives each row its size and time. The card of a get
    // reviews again each time it opens: its id names the day, and Data stays open for long.
    const ids = $derived(ready.map((row) => row.source).join(" "));
    const all = $derived(ids ? new CliQuery<GetReview>(getArgs(ids.split(" "), area, road)) : null);
    $effect(() => void all?.refresh());
    // svelte-ignore state_referenced_locally
    let opened = $state<string[] | null>(focus && ready.some((row) => row.source === focus) ? [focus] : null);
    const shown = $derived(opened ? new CliQuery<GetReview>(getArgs(opened, area, road)) : null);
    $effect(() => void shown?.refresh());

    const are = (n: number, what: string) => `${n} ${n === 1 ? "is" : "are"} ${what}`;
    const fetchBytes = $derived(all?.output?.work.filter((work) => work.action === "fetch").reduce((sum, work) => sum + (work.bytes ?? 0), 0) ?? 0);
    const prepares = $derived(ready.filter((row) => row.for_region.need === "prepare").length);
    const time = $derived.by(() => {
        const works = all?.output?.work.filter((work) => work.action === "prepare") ?? [];
        return works.length && works.every((work) => work.prepare?.cost.wall_ms) ? works.reduce((sum, work) => sum + (work.prepare?.cost.wall_ms ?? 0), 0) : null;
    });
    const heldBytes = $derived(disk.reduce((sum, row) => sum + row.for_region.held_bytes, 0));
    const bake = $derived(bakeHash({ area }));
</script>

<section class="card summary">
    <p>
        {#if !missing.length && !running.length}
            <span class="ready">All {rows.length} sources of {region.name} are on disk</span> ({size(heldBytes)}).
        {:else}
            {region.name} needs <b>{count(rows.length, "source")}</b>.
            {#if disk.length}<span class="ready">{are(disk.length, "on disk")}</span> ({size(heldBytes)}).{/if}
            {#if running.length}<span class="running">{are(running.length, "running")}</span>.{/if}
            {#if missing.length}<span class="missing">{are(missing.length, "missing")}</span>.{/if}
            {#if ready.length}
                {ready.length} can start now{#if all?.output}: {[...(fetchBytes ? [`${size(fetchBytes)} to fetch`] : []), ...(prepares ? [`${prepares} to prepare`] : [])].join(" and ")}{#if time}, {about(time)}{/if}{/if}.
            {/if}
            {#if waiting.length}{list(waiting)} {waiting.length === 1 ? "needs its access key" : "need their access keys"}.{/if}
        {/if}
    </p>
    <span class="grow"></span>
    {#if !missing.length && !running.length}
        <a class="primary" href={bake}>Bake {region.name}<Icon name="arrow" size={16} /></a>
    {:else if ready.length}
        <button type="button" class="primary" disabled={!!opened} onclick={() => (opened = ready.map((row) => row.source))}>Get the {ready.length} missing</button>
    {/if}
</section>

{#if shown && opened}
    <GetCard
        query={shown}
        heading={opened.join(" ") === ids ? `Get the ${count(ready.length, "missing source")} of ${region.name}` : `Get ${list(opened.map((id) => named(rows.find((row) => row.source === id)!)))} for ${region.name}`}
        {region}
        {waiting}
        close={() => (opened = null)}
        started={() => {
            opened = null;
            changed();
        }}
    />
{/if}

<details class="card" open={!!focus && !opened}>
    <summary>Source details · {rows.length} sources</summary>
    <SourceTable {region} review={all?.output ?? null} {runs} open={(at) => (opened = at)} {changed} />
</details>

<style>
    .summary {
        flex-direction: row;
        flex-wrap: wrap;
        align-items: center;
        gap: 12px 20px;
    }
    .summary .primary {
        color: var(--on-amber);
    }
    .summary p {
        flex: 1 1 28rem;
        font-size: 15px;
        line-height: 22px;
    }
</style>
