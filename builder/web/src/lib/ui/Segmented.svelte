<script module lang="ts">
    /** Arrow keys choose the next or previous radio of a radio group, or tab of a tab list, wrapping at the ends and stepping
     * past one that is off, and focus it. */
    export function radioKey(event: KeyboardEvent, index: number, count: number, choose: (index: number) => void): void {
        const step = event.key === 'ArrowRight' || event.key === 'ArrowDown' ? 1 : event.key === 'ArrowLeft' || event.key === 'ArrowUp' ? -1 : 0;
        if (!step) return;
        event.preventDefault();
        const keys = (event.currentTarget as HTMLElement).closest('[role="radiogroup"], [role="tablist"]')?.querySelectorAll<HTMLElement>('[role="radio"], [role="tab"]');
        let next = (index + step + count) % count;
        while (next !== index && keys?.[next]?.matches(':disabled')) next = (next + step + count) % count;
        choose(next);
        keys?.[next]?.focus();
    }
</script>

<script lang="ts" generics="T extends string">
    import Icon from './Icon.svelte';

    let { label, options, value, onChange, compact = false, columns = 0, wrap = false }: {
        label: string;
        /** `name` is the name of an option for a screen reader when its label is short, such as "Sunday" for "Sun". */
        options: { value: T; label: string; icon?: string; name?: string; disabled?: boolean }[];
        value: T;
        onChange: (value: T) => void;
        compact?: boolean;
        /** Lays the options out in a grid of this many columns instead of one row. */
        columns?: number;
        /** Lets the options take more rows, each option as wide as its label needs. */
        wrap?: boolean;
    } = $props();

    // A radio group keeps one tab stop, also when no option matches.
    const stop = $derived(options.some(option => option.value === value) ? value : options[0]?.value);
</script>

<!-- Joined keys in one row; in a grid or in rows that wrap, each key stands alone. -->
<div class="segmented" class:obc-join={!wrap && !columns} class:wrap class:grid={columns > 0} style:grid-template-columns={columns > 0 ? `repeat(${columns}, 1fr)` : undefined} role="radiogroup" aria-label={label}>
    {#each options as option, index (option.value)}
        <button
            type="button"
            class="obc-key"
            class:obc-small={compact}
            role="radio"
            aria-checked={value === option.value}
            aria-label={option.name}
            disabled={option.disabled}
            tabindex={stop === option.value ? 0 : -1}
            onclick={() => onChange(option.value)}
            onkeydown={(event) => radioKey(event, index, options.length, next => onChange(options[next].value))}
        >
            {#if option.icon}<Icon name={option.icon} size={15} />{/if}{option.label}
        </button>
    {/each}
</div>

<style>
    .segmented {
        display: flex;
    }
    button {
        flex: 1;
    }
    .grid {
        display: grid;
        gap: 6px;
    }
    .wrap {
        flex-wrap: wrap;
        gap: 6px;
    }
    .wrap button {
        flex: 1 1 auto;
    }
</style>
