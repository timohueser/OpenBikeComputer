<!-- A route or a ride in the home drawer: its picture, its name as the link of the card, and a short line. The tab of the
     drawer names the kind. The picture is too small for its credits, so the card gives them to the page. -->
<script lang="ts">
    import Cover from '../../lib/covers/Cover.svelte';
    import type { Library } from '../../lib/library/store';
    import { ROUTES } from '../../lib/routes';
    import { formatDistance } from '../../lib/settings/format';
    import type { Item } from '../routes/filter';

    let { library, item, oncredits }: { library: Library; item: Item; oncredits: (credits: string[]) => void } = $props();

    let credits = $state<string[]>([]);
    $effect(() => oncredits(credits));
    const meta = $derived(item.kind === 'ride'
        ? [new Date(item.at).toLocaleDateString('en-GB', { day: 'numeric', month: 'short' }), formatDistance(item.summary.lengthM)]
        : [item.summary && item.summary.days > 1 && `${item.summary.days} days`, item.summary && formatDistance(item.summary.lengthM)]);
</script>

<li class="card obc-frame">
    <div class="picture">
        {#if item.summary}<Cover {library} id={item.id} place="card" bind:credits />{/if}
    </div>
    <a class="open" href={`${item.kind === 'ride' ? ROUTES.ride : ROUTES.route}/${item.id}`}>{item.name}</a>
    <p class="meta">{meta.filter(Boolean).join(' · ')}</p>
</li>

<style>
    .card {
        position: relative;
        display: flex;
        flex-direction: column;
        min-width: 0;
        overflow: hidden;
        background: var(--parchment);
    }
    .card:hover {
        border-color: var(--line-strong);
    }
    .picture {
        position: relative;
        height: 96px;
        overflow: hidden;
        background: var(--parchment-2);
    }
    /* With no picture, the line has room around it on the ground of a picture. */
    .picture :global(.cover) {
        background: var(--parchment-2);
    }
    .picture :global(svg) {
        box-sizing: border-box;
        padding: 12px;
    }
    .open, .meta {
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
    }
    .open {
        padding: 8px 10px 0;
        color: var(--ink);
        font: 700 15px/1.3 var(--sans);
        text-decoration: none;
    }
    /* The name is the one link of the card: it covers the whole card. */
    .open::after {
        position: absolute;
        inset: 0;
        content: '';
    }
    /* The row of cards scrolls and would cut an outline outside the card. */
    .open:focus-visible {
        outline: none;
    }
    .open:focus-visible::after {
        outline: 2px solid var(--ink);
        outline-offset: -2px;
    }
    .meta {
        margin: 0;
        padding: 1px 10px 9px;
        color: var(--ink-soft);
        font: 400 13px/1.45 var(--mono);
    }
</style>
