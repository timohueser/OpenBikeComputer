<script lang="ts">
    import type { CliQuery } from "../../lib/data/query.svelte";
    import { count, list, size } from "../../lib/data/shapes";
    import { about, modelsOf, referenceOf, versionText, type GetReview, type RegionSources, type Work } from "../../lib/data/sources";
    import Action from "./Action.svelte";
    import Failure from "./Failure.svelte";

    // What a get starts, in order, with the disk that it needs and its time where a review gives
    // one. Nothing runs before Start, and the run goes on when the page closes.
    let {
        query,
        heading,
        region,
        waiting,
        close,
        started,
    }: {
        query: CliQuery<GetReview>;
        heading: string;
        region: RegionSources;
        /** The sources of the area that wait for their access key. */
        waiting: string[];
        close: () => void;
        started: () => void;
    } = $props();

    const review = $derived(query.output);
    const use = (id: string) => region.sources.find((at) => at.source === id)?.use ?? id;
    function what(work: Work): string {
        const models = modelsOf(region, work.source);
        const noun = referenceOf(work.source)?.models?.noun;
        if (work.action === "prepare") return [use(work.source), ...(models.length && noun ? [count(models.length, noun)] : [])].join(" · ");
        return [use(work.source), ...(work.version ? [versionText(work.version)] : [])].join(" · ");
    }
    function bytes(work: Work): string {
        const cost = work.prepare?.cost;
        if (cost) return [`downloads ${size(cost.store_bytes)}`, ...(cost.archive_bytes !== null ? [`keeps ${size(cost.archive_bytes)}`] : [])].join(", ");
        return work.bytes !== null ? size(work.bytes) : "size unknown";
    }
    const free = $derived(review?.machine.store_free_bytes ?? null);
</script>

<section class="card get" aria-label={heading}>
    <h2>{heading}</h2>
    {#if query.error}
        <Failure error={query.error} />
    {:else if !review}
        <p class="soft">Reviewing what it starts…</p>
    {:else}
        <table>
            <tbody>
                {#each review.work as work (work.source)}
                    <tr>
                        <th scope="row">{work.action === "fetch" ? "Fetch" : "Prepare"}</th>
                        <td>{what(work)}</td>
                        <td class="num">{bytes(work)}</td>
                        <td class="num soft">{work.prepare?.cost.wall_ms ? about(work.prepare.cost.wall_ms) : ""}</td>
                    </tr>
                {/each}
            </tbody>
        </table>
        <p class="soft">
            {#if waiting.length}{list(waiting)} {waiting.length === 1 ? "waits" : "wait"} for {waiting.length === 1 ? "its access key" : "their access keys"}.{/if}
            {#if free !== null}The disk keeps {size(Math.max(0, free - review.store_bytes))} free.{/if}
            Closing this page does not stop {review.work.length === 1 ? "it" : "them"}.
        </p>
        {#if review.machine.refusals.length}<p class="missing">This computer cannot do it: {review.machine.refusals.join("; ")}.</p>{/if}
    {/if}
    <div class="buttons">
        {#if review}
            <Action label="Start" args={review.args} primary folded disabled={!!review.machine.refusals.length} ondone={started} />
        {/if}
        <button type="button" onclick={close}>Cancel</button>
    </div>
</section>

<style>
    .get {
        gap: 12px;
        border-color: color-mix(in srgb, var(--amber) 70%, transparent);
    }
    th {
        width: 90px;
        color: var(--ink);
        font-size: 14px;
    }
    :is(th, td) {
        border: 0;
        padding: 6px 12px 6px 0;
    }
    .num {
        text-align: right;
        white-space: nowrap;
    }
    .buttons {
        display: flex;
        flex-wrap: wrap;
        align-items: flex-start;
        gap: 8px 10px;
    }
    @media (max-width: 760px) {
        tr {
            display: grid;
            grid-template-columns: 80px minmax(0, 1fr);
        }
        .num {
            grid-column: 2;
            text-align: left;
            padding-top: 0;
        }
    }
</style>
