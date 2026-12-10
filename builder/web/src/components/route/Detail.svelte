<script lang="ts">
    import { tick, type ComponentProps, type Snippet } from 'svelte';
    import Icon from '../../lib/ui/Icon.svelte';
    import Menu from '../../lib/ui/Menu.svelte';
    import { ROUTES } from '../../lib/routes';

    /** The frame of the Route page and the Ride page: the head with the key back, the title, its line and the keys, then
     * the left card and the picture side by side, and `children` under them. The frame is as high as the page: the cards
     * take the height that the children leave, down to their least height, so a bottom card keeps its rows low in a low
     * window. No child is a scroll box, so a menu or a panel of a bottom card is never cut. */
    let { message, action, back = { label: 'Routes', href: ROUTES.routes }, name, nameLabel, onrename, more = [], failure, mark, tags, meta, buttons, left, picture, children }: {
        /** Shows instead of the page, for example while the record loads. */
        message?: string;
        /** A link or a button after the message. */
        action?: Snippet;
        /** The key back, before the title and under a message. `onclick` can take the click in place of the link. */
        back?: { label: string; href: string; onclick?: (event: MouseEvent) => void };
        name: string;
        /** The label of the name field, such as "Route name". */
        nameLabel?: string;
        /** Gets a new name that differs from `name`, at most 120 characters. With it, the menu "More" starts with Rename. */
        onrename?: (name: string) => void;
        /** The items of the menu "More", the first key at the end of the head. */
        more?: ComponentProps<typeof Menu>['items'];
        /** The error of the last action, under the head. */
        failure?: string;
        /** Before the name. */
        mark?: Snippet;
        /** After the name. */
        tags?: Snippet;
        /** The line under the name. */
        meta?: Snippet;
        /** The keys after "More". */
        buttons?: Snippet;
        left?: Snippet;
        picture?: Snippet;
        children?: Snippet;
    } = $props();

    let renaming = $state(false), input = $state<HTMLInputElement>();
    const items = $derived([...onrename ? [{ label: 'Rename', run: () => void startRename() }] : [], ...more]);

    // A new record ends a rename; a page shows its message while the next record loads.
    $effect(() => { void [name, message]; renaming = false; });

    async function startRename() {
        renaming = true;
        await tick();
        input?.select();
    }

    function rename() {
        const next = input?.value.trim().slice(0, 120);
        renaming = false;
        if (next && next !== name) onrename?.(next);
    }
</script>

{#snippet backKey()}<a class="obc-key back" href={back.href} onclick={back.onclick}><Icon name="back" />{back.label}</a>{/snippet}

<div class="detail" class:fill={!message && (left || picture)}>
    {#if message}
        <div class="body">
            <p class="message">{message}</p>
            {@render action?.()}
            {@render backKey()}
        </div>
    {:else}
        <header>
            {@render backKey()}
            <div class="title">
                <div class="name">
                    {#if renaming}
                        <input bind:this={input} aria-label={nameLabel} value={name}
                            onkeydown={event => { if (event.key === 'Enter') rename(); else if (event.key === 'Escape') renaming = false; }}
                            onblur={() => renaming = false} />
                    {:else}
                        {@render mark?.()}
                        <h1>{name}</h1>
                    {/if}
                    {@render tags?.()}
                </div>
                {#if meta}<p class="meta">{@render meta()}</p>{/if}
            </div>
            {#if items.length || buttons}
                <nav class="keys" aria-label="Actions">
                    {#if items.length}<Menu label="More" icon="more" buttonClass="obc-key obc-square" {items} />{/if}
                    {@render buttons?.()}
                </nav>
            {/if}
        </header>
        <div class="body">
            {#if failure}<p class="failure" role="alert">{failure}</p>{/if}
            {#if left || picture}
                <div class="cards">
                    {@render left?.()}
                    {@render picture?.()}
                </div>
            {/if}
            {@render children?.()}
        </div>
    {/if}
</div>

<style>
    .detail {
        display: flex;
        flex-direction: column;
        min-height: 100%;
        background: var(--panel);
    }
    .fill {
        height: 100%;
    }
    .fill .body {
        min-height: 0;
    }
    header {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 10px 16px;
        padding: 14px 24px;
        border-bottom: 1px solid var(--line);
        background: var(--parchment);
    }
    .body {
        display: flex;
        flex: 1;
        flex-direction: column;
        gap: 14px;
        padding: 22px 24px 30px;
    }
    .message {
        margin: 10px 0 0;
    }
    .body > .back {
        align-self: flex-start;
    }
    .title {
        flex: 1;
        min-width: 0;
    }
    .name {
        display: flex;
        align-items: center;
        gap: 10px;
        min-width: 0;
    }
    h1 {
        overflow: hidden;
        margin: 0;
        font: 800 26px/1.15 var(--sans);
        letter-spacing: -.01em;
        text-overflow: ellipsis;
        white-space: nowrap;
    }
    /* The name stays where the title was, in the same letters. */
    .name input {
        width: min(480px, 100%);
        margin: -1px 0 -1px -7px;
        padding: 0 6px;
        border: 1px solid var(--line-strong);
        border-radius: var(--radius-control);
        background: var(--panel);
        color: var(--ink);
        font: 800 26px/1.15 var(--sans);
        letter-spacing: -.01em;
    }
    .name :global(.plain) {
        flex: none;
        color: var(--ink-soft);
        font-size: 15px;
    }
    .meta {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 5px;
        margin: 2px 0 0;
        color: var(--ink-soft);
        font-size: 14px;
    }
    .keys {
        display: flex;
        flex-wrap: wrap;
        gap: 8px;
        margin-left: auto;
    }
    .failure {
        margin: 0;
        color: var(--coral);
    }
    .cards {
        display: grid;
        flex: 1;
        grid-template-columns: 300px 1fr;
        grid-template-rows: minmax(0, 1fr);
        gap: 14px;
        min-height: 160px;
    }
    @media (max-width: 760px) {
        header {
            padding: 12px 16px;
        }
        .fill {
            height: auto;
        }
        /* The key back and the other keys on one line, the title under them. */
        .title {
            flex-basis: 100%;
            order: 1;
        }
        h1, .name input {
            font-size: 21px;
        }
        /* A menu key with an icon shows the icon only, so that the keys keep to the line of the key back. */
        .keys :global(.obc-key:has(> .name)) {
            width: 38px;
            padding: 0;
        }
        .keys :global(.obc-key > .name) {
            position: absolute;
            width: 1px;
            height: 1px;
            overflow: hidden;
            clip-path: inset(50%);
            white-space: nowrap;
        }
        h1 {
            white-space: normal;
        }
        .body {
            padding: 16px 16px 24px;
        }
        .cards {
            grid-template-columns: 1fr;
            grid-template-rows: auto;
        }
    }
</style>
