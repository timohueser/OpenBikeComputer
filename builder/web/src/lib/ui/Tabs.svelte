<script lang="ts" generics="T extends string">
    import { radioKey } from './Segmented.svelte';

    /** Folder tabs: each changes what the panel under them shows. They stand on the edge of that panel, which draws the
     * line under them. Joined keys set a value; tabs never do. */
    let { label, options, value, onChange, controls }: {
        label: string;
        /** `count` stands after the label in figures, such as the number of routes. */
        options: { value: T; label: string; count?: number }[];
        value: T;
        onChange: (value: T) => void;
        /** The id of the panel that the tabs change. */
        controls?: string;
    } = $props();

    // A tab list keeps one tab stop, also when no tab matches.
    const stop = $derived(options.some(option => option.value === value) ? value : options[0]?.value);
</script>

<div class="tabs" role="tablist" aria-label={label}>
    {#each options as option, index (option.value)}
        <button type="button" role="tab" aria-selected={value === option.value} aria-controls={controls}
            tabindex={stop === option.value ? 0 : -1} onclick={() => onChange(option.value)}
            onkeydown={event => radioKey(event, index, options.length, next => onChange(options[next].value))}>
            {option.label}{#if option.count !== undefined}{' '}<span>{option.count.toLocaleString('en')}</span>{/if}
        </button>
    {/each}
</div>

<style>
    .tabs {
        display: flex;
        align-items: flex-end;
        gap: 3px;
    }
    button {
        box-sizing: border-box;
        height: 30px;
        padding: 0 14px;
        border: 1px solid var(--line);
        border-bottom: 0;
        border-radius: var(--radius-frame) var(--radius-frame) 0 0;
        background: var(--tan-1);
        color: var(--ink-soft);
        font: 600 14px/1 var(--sans);
        white-space: nowrap;
        cursor: pointer;
    }
    [aria-selected="true"] {
        height: 33px;
        background: var(--panel);
        color: var(--ink);
        font-weight: 700;
    }
    span {
        font-family: var(--mono);
        font-variant-numeric: tabular-nums;
    }
</style>
