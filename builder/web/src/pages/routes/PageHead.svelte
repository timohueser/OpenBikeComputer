<!-- The head of a page with a list. The tabs of the page are its title, since the top bar names the page; a page with no
     tabs shows its title there. On a phone the keys are under the line of the head, on the page. -->
<script lang="ts">
    import type { Snippet } from 'svelte';

    let { title, tabs, children }: {
        title: string;
        /** `Tabs` with `title`: they stand for the title, which stays for a screen reader. */
        tabs?: Snippet;
        /** The keys at the end. */
        children?: Snippet;
    } = $props();
</script>

<header>
    <h1 class:visually-hidden={tabs}>{title}</h1>
    {#if tabs}<div class="tabs">{@render tabs()}</div>{/if}
    {#if children}<nav class="buttons" aria-label={title}>{@render children()}</nav>{/if}
</header>

<style>
    header {
        display: flex;
        flex: none;
        align-items: center;
        gap: 20px;
        padding: 0 16px;
        border-bottom: 1px solid var(--line);
    }
    /* A title is as an open tab, so the head has one form with tabs and with none. */
    h1, .tabs {
        margin: 0;
        font: 800 20px/1 var(--sans);
        letter-spacing: -.01em;
    }
    h1, .tabs :global([role="tab"]) {
        min-height: calc(var(--page-bar-height) - 1px);
        align-content: center;
    }
    .buttons {
        display: flex;
        gap: 8px;
        margin-left: auto;
        padding-bottom: 2px;
    }
    @media (max-width: 760px) {
        /* The title or the tabs have the first row and the line of the head. The keys are under the line, on the page,
           on either tab in the same place. In a narrow window the words are smaller and nearer, so that long counts have
           room: the gap goes from 16 px at 320 px to 26 px from 360 px. */
        header {
            flex-wrap: wrap;
            gap: 0;
            padding: 0;
            border-bottom: 0;
        }
        h1, .tabs {
            box-sizing: border-box;
            width: 100%;
            padding-inline: 16px;
            border-bottom: 1px solid var(--line);
        }
        .tabs :global([role="tablist"]) {
            column-gap: clamp(16px, 25vw - 64px, 26px);
        }
        .buttons {
            flex-wrap: wrap;
            box-sizing: border-box;
            width: 100%;
            margin: 0;
            padding: 12px 16px 0;
            background: var(--panel);
        }
    }
</style>
