<!-- The home view behind the hero, and the box that names it. With no live set, nothing: the hero keeps its plain ground.
     The data credits of the view and of the pictures of the cards are in the box, else in a fold-out alone. -->
<script lang="ts">
    import CreditText from '../../components/planner/CreditText.svelte';
    import { onMount } from 'svelte';
    import { router } from '../../lib/router.svelte';
    import { ROUTES } from '../../lib/routes';
    import Icon from '../../lib/ui/Icon.svelte';
    import { imageUrl, loadManifest, viewAt, type Manifest } from './views';

    let { now, cards = [], shown = $bindable(false) }: {
        now: Date;
        /** The credits of the pictures of the cards, which show no credits of their own. */
        cards?: string[];
        /** A view shows, so the text over it is light. */
        shown?: boolean;
    } = $props();

    let manifest = $state.raw<Manifest>(), broken = $state(false);
    let retried = false;
    const chosen = $derived(manifest && !broken ? viewAt(manifest, now) : undefined);
    const credits = $derived([...new Set([...chosen ? manifest!.credits : [], ...cards])]);

    $effect(() => { shown = !!chosen; });
    onMount(() => { void loadManifest().then(next => { manifest = next; }); });

    /** An image that fails means that its set is no longer live: a new set shows, the same set or none gives the plain ground. */
    async function failed() {
        const before = manifest?.set;
        if (retried) return void (broken = true);
        retried = true;
        const next = await loadManifest(true);
        if (next && next.set !== before) manifest = next;
        else broken = true;
    }
</script>

{#snippet dataCredits()}
    <details class="credits">
        <summary>Data credits <Icon name="down" size={14} /></summary>
        <p><CreditText text={credits.join(' · ')} /></p>
    </details>
{/snippet}

{#if chosen}
    <img class="backdrop" src={imageUrl(manifest!, chosen.view, chosen.slot)} alt="" decoding="async" onerror={failed} />
    <div class="shade"></div>
    <aside class="box obc-frame" aria-label="You look at">
        <h2>{chosen.view.name}</h2>
        <p class="region">{chosen.view.region}</p>
        <button type="button" class="plan obc-key obc-small" onclick={() => router.go(`${ROUTES.planner}/new`, { place: { lon: chosen.view.lon, lat: chosen.view.lat } })}>
            Plan a route here
        </button>
        {#if credits.length}{@render dataCredits()}{/if}
    </aside>
{:else}
    {#if credits.length}<div class="box alone obc-frame">{@render dataCredits()}</div>{/if}
{/if}

<style>
    .backdrop {
        position: absolute;
        inset: 0;
        width: 100%;
        height: 100%;
        object-fit: cover;
    }
    .box {
        position: absolute;
        z-index: 1;
        right: 40px;
        bottom: 24px;
        display: grid;
        grid-template-columns: auto 1fr;
        min-width: 280px;
        max-width: 340px;
        padding: 12px 14px;
        color: var(--ink);
        text-shadow: none;
    }
    /* The view is a photograph, the same in both looks, and so is the edge of the box on it. */
    .box:not(.alone) {
        border-color: rgb(28 27 20 / 0.5);
    }
    p {
        margin: 0;
    }
    h2, .region {
        grid-column: 1 / -1;
    }
    .region {
        color: var(--ink-soft);
        font-size: 13px;
    }
    h2 {
        margin: 0 0 1px;
        font: 700 16px/1.3 var(--sans);
    }
    /* A shade under the text, so that light text reads on a bright view. */
    .shade {
        position: absolute;
        inset: 0;
        background: linear-gradient(100deg, rgb(22 21 15 / 0.66), rgb(22 21 15 / 0.34) 36%, transparent 62%);
    }
    .alone {
        display: block;
        min-width: 0;
        padding: 4px 10px;
    }
    /* The one key of the box and the fold-out of the credits share a line; the open credits take the width under it. */
    .plan, .credits {
        grid-row: 3;
        margin-top: 10px;
    }
    .plan {
        z-index: 1;
        grid-column: 1;
        justify-self: start;
    }
    .credits {
        grid-column: 1 / -1;
        color: var(--ink-soft);
        font-size: 13px;
    }
    /* As wide as its text, so the key beside it never covers it. */
    .credits summary {
        display: flex;
        align-items: center;
        gap: 4px;
        width: fit-content;
        height: 32px;
        margin-left: auto;
        list-style: none;
        cursor: pointer;
    }
    .credits summary::-webkit-details-marker {
        display: none;
    }
    .credits[open] summary :global(svg) {
        transform: rotate(180deg);
    }
    .alone .credits {
        margin: 0;
    }
    .alone summary {
        height: 24px;
        margin-left: 0;
    }
    .credits p {
        max-height: 120px;
        margin-top: 4px;
        overflow: auto;
    }
    /* On a phone the box has the width of the hero, at its bottom over the tabs of the drawer, in the place that the hero
       keeps free. */
    @media (max-width: 760px) {
        .shade {
            background: linear-gradient(180deg, rgb(22 21 15 / 0.66), rgb(22 21 15 / 0.34) 40%, transparent 65%);
        }
        .box {
            right: 16px;
            bottom: 47px;
            left: 16px;
            max-width: none;
        }
        .alone {
            left: auto;
        }
    }
</style>
