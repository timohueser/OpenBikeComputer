<script lang="ts">
    import { dataHash } from "../../lib/data/screens";
    import { prepareOf, type Note } from "../../lib/data/shapes";

    // A note of a review. A note that names `obc data source prepare` links Sources, which prepares it,
    // for the region of the review.
    let { note, region }: { note: Note; region: string } = $props();

    const prepare = $derived(prepareOf(note.text));
</script>

<p>
    {prepare ? note.text.split(" Fix: ")[0] : note.text}
    {#if prepare}
        <a href="{dataHash({ flag: "--region", value: prepare.region ?? region })}&source={prepare.id}">Prepare {prepare.id}</a>
    {/if}
</p>
