<script lang="ts">
    import { onMount } from 'svelte';
    import { fade } from 'svelte/transition';
    import CreditText from '../../components/planner/CreditText.svelte';
    import Icon from '../../lib/ui/Icon.svelte';
    import { speed, still } from '../../lib/ui/motion';
    import Caption from './Caption.svelte';
    import { imageUrl, loadManifest, viewAt, type Manifest, type Slot } from './views';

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

    // Key by request. A rider can select the same slot again while its image is still fading out.
    type Picture = { slot: Slot };
    let active = $derived(chosen && { slot: chosen.slot });
    let pending = $state.raw<Picture>(), problem = $state(false);
    let sceneHeight = $state(0), captionHeight = $state(0);

    function leave(image: HTMLImageElement) {
        return fade(image, { duration: still() || !image.naturalWidth ? 0 : speed.draw });
    }

    function choose(slot: Slot) {
        problem = false;
        pending = slot === active?.slot ? undefined : { slot };
    }

    // Keep the current picture until its replacement is ready to paint, even without the fade.
    async function loaded(picture: Picture, image: HTMLImageElement) {
        if (picture !== pending) return;
        try {
            await image.decode();
        } catch {
            await failed(picture);
            return;
        }
        if (picture !== pending) return;
        active = picture;
        pending = undefined;
    }

    $effect(() => { shown = !!chosen; });
    onMount(() => { void loadManifest().then(next => { manifest = next; }); });

    async function failed(picture: Picture) {
        if (picture === pending) {
            problem = true;
            pending = undefined;
            return;
        }
        if (picture !== active) return;
        // The initial image may belong to a set that is no longer live.
        pending = undefined;
        const before = manifest?.set;
        if (retried) return void (broken = true);
        retried = true;
        const next = await loadManifest(true);
        if (picture !== active) return;
        if (next && next.set !== before) manifest = next;
        else broken = true;
    }
</script>

{#snippet dataCredits()}
    {#if credits.length || chosen?.view.elevation}
        <details class="credits">
            <summary>Data credits <Icon name="down" size={14} /></summary>
            <div class="sources">
                {#if chosen?.view.elevation}
                    <a href={chosen.view.elevation.source} target="_blank" rel="noreferrer">Elevation source</a>
                {/if}
                <p><CreditText text={credits.join(' · ')} /></p>
            </div>
        </details>
    {/if}
{/snippet}

{#if chosen && active}
    <div class="scene" bind:clientHeight={sceneHeight}>
        {#each pending ? [active, pending] : [active] as picture (picture)}
            <img class="backdrop" class:loading={picture !== active} src={imageUrl(manifest!, chosen.view, picture.slot)} alt="" decoding="async"
                onload={event => loaded(picture, event.currentTarget as HTMLImageElement)} onerror={() => failed(picture)} out:leave />
        {/each}
    </div>
    <div class="shade"></div>
    <aside class="box" aria-label="You look at" bind:clientHeight={captionHeight} style:--space="{sceneHeight - captionHeight}px">
        <Caption view={chosen.view} active={active.slot} pending={!!pending} {problem} {choose}>{@render dataCredits()}</Caption>
    </aside>
{:else if credits.length}
    <div class="box alone obc-frame">{@render dataCredits()}</div>
{/if}

<style>
    .scene, .backdrop, .shade, .box {
        position: absolute;
    }
    .scene, .shade {
        inset: 0;
    }
    .scene {
        isolation: isolate;
    }
    .backdrop {
        width: 100%;
        height: 100%;
        object-fit: cover;
    }
    .loading {
        visibility: hidden;
    }
    /* The outgoing image fades over its replacement. */
    .backdrop:global([inert]) {
        z-index: 1;
    }
    .shade {
        --scrim: rgb(22 21 15 / 0.66);
        --caption: linear-gradient(0deg, var(--scrim) 165px, transparent 290px);
        background: linear-gradient(90deg, var(--scrim) min(500px, 48%), transparent 75%), var(--caption);
    }
    .box {
        z-index: 1;
        right: 40px;
        bottom: var(--caption-bottom);
        max-width: var(--box-width);
    }
    .box:has(details[open]) {
        z-index: 3;
    }
    .credits {
        border-top: 1px solid var(--line);
        margin-top: 12px;
        font-size: 13px;
    }
    summary {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: 4px;
        min-height: 36px;
        font-size: 14px;
        font-weight: 600;
        list-style: none;
        cursor: pointer;
    }
    summary::-webkit-details-marker {
        display: none;
    }
    .credits[open] summary :global(svg) {
        transform: rotate(180deg);
    }
    .sources {
        overflow-wrap: anywhere;
    }
    p {
        margin: 6px 0;
    }
    a {
        color: var(--link);
    }
    .alone {
        padding: 4px 10px;
    }
    .alone .credits {
        margin: 0;
        border: 0;
    }
    .alone .sources {
        position: absolute;
        bottom: calc(100% + 6px);
        right: 0;
        width: min(var(--box-width), 100vw - 32px);
        max-height: 120px;
        padding: 10px;
        overflow: auto;
        border-radius: var(--radius-frame);
        background: var(--panel);
        color: var(--ink);
    }
    @media (max-width: 760px) {
        .shade {
            --caption: linear-gradient(0deg, var(--scrim) 184px, transparent 310px);
            background: linear-gradient(180deg, var(--scrim) 50%, transparent 78%), var(--caption);
        }
        .box {
            right: 16px;
            left: 16px;
            max-width: none;
        }
        .alone {
            left: auto;
        }
    }
</style>
