<script lang="ts" generics="T extends string">
    import { radioKey } from './Segmented.svelte';

    /** Tabs: each changes what the panel under them shows. Folder tabs stand on the edge of that panel, which draws the
     * line under them. As the title of a page they are words in the type of the place they stand in, the open one in
     * ink with a bar under it. Joined keys set a value; tabs never do. */
    let { label, options, value, onChange, controls, title = false }: {
        label: string;
        /** `count` stands after the label in figures, such as the number of routes. While an option has the key and no
         * number yet, a title keeps room for two figures, so a count that comes late moves the next word little or not. */
        options: { value: T; label: string; count?: number }[];
        value: T;
        onChange: (value: T) => void;
        /** The id of the panel that the tabs change. */
        controls?: string;
        title?: boolean;
    } = $props();

    // A tab list keeps one tab stop, also when no tab matches.
    const stop = $derived(options.some(option => option.value === value) ? value : options[0]?.value);
</script>

<div class={title ? 'title' : 'folder'} role="tablist" aria-label={label}>
    {#each options as option, index (option.value)}
        <button type="button" role="tab" aria-selected={value === option.value} aria-controls={controls}
            tabindex={stop === option.value ? 0 : -1} onclick={() => onChange(option.value)}
            onkeydown={event => radioKey(event, index, options.length, next => onChange(options[next].value))}>
            <span class="word">{option.label}{#if 'count' in option}{' '}<span class="count">{option.count?.toLocaleString('en')}</span>{/if}</span>
        </button>
    {/each}
</div>

<style>
    /* `:where` keeps a rule that the place of the tabs may change as light as an element rule. */
    div {
        display: flex;
        align-items: flex-end;
        gap: 3px;
    }
    button {
        box-sizing: border-box;
        white-space: nowrap;
        cursor: pointer;
    }
    :where(.folder) button {
        height: 30px;
        padding: 0 14px;
        border: 1px solid var(--line);
        border-bottom: 0;
        border-radius: var(--radius-frame) var(--radius-frame) 0 0;
        background: var(--tan-1);
        color: var(--ink-soft);
        font: 600 14px/1 var(--sans);
    }
    :where(.folder) [aria-selected="true"] {
        height: 33px;
        background: var(--panel);
        color: var(--ink);
        font-weight: 700;
    }
    .count {
        font-family: var(--mono);
        font-variant-numeric: tabular-nums;
    }
    .title {
        gap: 26px;
    }
    /* The place gives the padding: the bar is at the bottom edge of the tab and 1 px under it, on the line of a head. */
    :where(.title) button {
        padding: 0;
        border: 0;
        background: none;
        color: var(--ink-faint);
        font: inherit;
        letter-spacing: inherit;
        transition: color var(--tint) var(--arrive);
    }
    .title [aria-selected="false"]:hover {
        color: var(--ink-soft);
    }
    .title [aria-selected="true"] {
        box-shadow: inset 0 -2px 0 var(--ink), 0 1px 0 var(--ink);
        color: var(--ink);
    }
    .title .count {
        color: var(--ink-faint);
        font-size: 15px;
        font-weight: 400;
        letter-spacing: 0;
    }
    .title .count:empty {
        display: inline-block;
        min-width: 2ch;
    }
    /* The ring is around the word, not around the whole height of the head. */
    .title button:focus-visible {
        outline: 0;
    }
    .title button:focus-visible .word {
        border-radius: 2px;
        outline: 2px solid var(--ink);
        outline-offset: 4px;
    }
</style>
