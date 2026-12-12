<script lang="ts">
    import { config } from '../../lib/planner/map-data';
    import Icon from '../../lib/ui/Icon.svelte';
    import CreditText from './CreditText.svelte';
    /** The credits of an image of the map data, behind a button in a lower corner of the positioned parent. A credit
     * with `href` is a link, such as the licence of a source. */
    let { credits, side = 'right' }: { credits: (string | { text: string; href: string })[]; side?: 'left' | 'right' } = $props();
    let open = $state(false);
    let box = $state<HTMLElement>();
    const id = $props.id();
</script>

<svelte:window onclick={event => { if (open && !box?.contains(event.target as Node)) open = false; }} />

{#if credits.length}
    <div class="credits {side}" bind:this={box}>
        <button type="button" class="map-credit-key" aria-label="Credits" aria-controls={id} aria-expanded={open} onclick={() => open = !open}>
            <Icon name={open ? 'close' : 'info'} size={16} />
        </button>
        <small {id} class="map-credit-text" hidden={!open}>
            {#each credits as credit, i (i)}
                {@const text = typeof credit === 'string' ? credit : credit.text}
                {@const href = typeof credit !== 'string' ? credit.href : text === config.attribution ? 'https://www.openstreetmap.org/copyright' : text === 'Protomaps' ? 'https://protomaps.com' : null}
                {#if i}{' · '}{/if}{#if href}<a {href} target="_blank" rel="noreferrer">{text}</a>{:else}<CreditText {text} />{/if}
            {/each}
        </small>
    </div>
{/if}

<style>
    .credits {
        position: absolute;
        z-index: 3;
        bottom: max(10px, env(safe-area-inset-bottom));
        display: flex;
        flex-direction: column-reverse;
        gap: 4px;
    }
    .right {
        right: max(10px, env(safe-area-inset-right));
        align-items: flex-end;
    }
    .left {
        left: max(10px, env(safe-area-inset-left));
        align-items: flex-start;
    }
    small {
        max-width: min(320px, 70vw);
        max-height: 40vh;
        overflow: auto;
    }
</style>
