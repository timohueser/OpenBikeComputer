<script lang="ts">
    import type { Snippet } from 'svelte';

    /** A selected part of a line: its numbers as `text` or as `figures`, the key that clears the part and the `keys`
     * after it. With `row`, it is a row of its own under the lines, on the paper, with the tag "Selected"; without, a
     * line of text in the head of the planner's profile. The numbers have the `id`, so that the line can name them as
     * its description. */
    let { text, figures, clear = 'Clear', onclear, keys, row = false, id, zoom }: {
        text?: string;
        figures?: Snippet;
        /** The name of the key that clears the part, such as "Whole ride". */
        clear?: string;
        onclear: () => void;
        keys?: Snippet;
        row?: boolean;
        zoom?: { active: boolean; canZoom: boolean; apply: () => void; reset: () => void };
        id?: string;
    } = $props();
</script>

<!-- On one line: a space between the parts would show in the text of the part. -->
<div class="part" class:row>{#if row}<span class="obc-tag">Selected</span>{/if}<div {id} class="numbers">{#if figures}{@render figures()}{:else}<span class="text">{text}</span>{/if}</div><span class="keys"><button type="button" class={row ? 'obc-key obc-small' : 'clear'} onclick={onclear}>{clear}</button>{@render keys?.()}</span></div>
{#if zoom?.active || zoom?.canZoom}
    <button type="button" class="obc-key obc-small" onclick={zoom.canZoom ? zoom.apply : zoom.reset}>{zoom.canZoom ? 'Zoom to selection' : 'Reset zoom'}</button>
    {#if zoom.active && zoom.canZoom}<button type="button" class="obc-key obc-small" onclick={zoom.reset}>Reset zoom</button>{/if}
{/if}

<style>
    .part {
        display: flex;
        align-items: baseline;
        gap: 10px;
        margin-left: 4px;
    }
    .row {
        flex-wrap: wrap;
        align-items: center;
        gap: 8px 16px;
        margin: 0;
        padding: 10px 12px;
        border: 1px solid var(--line);
        border-radius: var(--radius-frame);
        background: var(--parchment);
    }
    /* The numbers lay out as items of the part. */
    .numbers {
        display: contents;
    }
    .text {
        font-size: 13px;
        font-variant-numeric: tabular-nums;
    }
    .row .keys {
        display: flex;
        gap: 8px;
        margin-left: auto;
    }
    .clear {
        padding: 0;
        border: 0;
        background: none;
        color: var(--ink-soft);
        font-size: 13px;
        text-decoration: underline;
        transition: color var(--tint) var(--arrive);
    }
    .clear:hover {
        color: var(--ink);
    }
</style>
