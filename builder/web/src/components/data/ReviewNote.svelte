<script lang="ts">
    import { dataHash } from "../../lib/data/screens";
    import { prepareOf, type Note } from "../../lib/data/shapes";

    // A note of a review. A note that names `obc data source prepare` links Data, which prepares it,
    // for the region of the review.
    let { note, region, tone }: { note: Note; region: string; tone: "missing" | "stale" } = $props();

    const prepare = $derived(prepareOf(note.text));
</script>

<p class={tone}>
    <b>{note.layer}</b> · {note.text}
    {#if prepare}
        <a href={dataHash({ flag: "--region", value: prepare.region ?? region })}>Prepare {prepare.id} on Data</a>
    {/if}
</p>
