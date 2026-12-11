<script lang="ts">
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
    <!-- Touch has no hover, so a tap toggles the credits. -->
    <div class="credits {side}" class:open bind:this={box}>
        <small {id} role="tooltip">
            {#each credits as credit, i (i)}{#if i}{' · '}{/if}{#if typeof credit === 'string'}<CreditText text={credit} />{:else}<a href={credit.href} target="_blank" rel="noreferrer">{credit.text}</a>{/if}{/each}
        </small>
        <button type="button" class="obc-key obc-square" aria-label="Credits" aria-describedby={id}
            onclick={event => { if ('pointerType' in event && event.pointerType === 'touch') open = !open; }}>
            <Icon name="info" size={16} />
        </button>
    </div>
{/if}

<style>
    .credits {
        position: absolute;
        z-index: 2;
        bottom: max(10px, env(safe-area-inset-bottom));
        display: flex;
        flex-direction: column;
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
        display: none;
        max-width: min(320px, 70vw);
        padding: 5px 10px;
        border: 1.5px solid var(--ink);
        border-radius: var(--radius-frame);
        background: var(--panel);
        color: var(--ink-soft);
        font: 12px/1.4 var(--sans);
    }
    a {
        color: inherit;
    }
    /* A round key, flat on the picture. Doubled, as the key. */
    .obc-key.obc-key {
        width: 28px;
        height: 28px;
        border-radius: 50%;
        box-shadow: none;
    }
    /* A tap leaves :hover and :focus on the button: only a real hover and keyboard focus show the credits. */
    .credits:is(.open, :has(:focus-visible)) small {
        display: block;
    }
    @media (hover: hover) {
        .credits:hover small {
            display: block;
        }
    }
</style>
