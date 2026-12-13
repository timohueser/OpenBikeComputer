<script lang="ts">
    import type { Figure } from './figure';
    import Icon from './Icon.svelte';
    import { unitApart } from '../settings/format';

    /** A row of figures (`obc-figs`), each a name under its value. The unit of a text, such as "18.7 km", is small with
     * the space before it, unless the figure gives its `unit`. `small` figures stand in a row of keys. */
    let { figures, label, small = false }: {
        figures: (Figure & { unit?: string })[];
        label?: string;
        small?: boolean;
    } = $props();
</script>

<dl class="obc-figs" class:small aria-label={label}>
    {#each figures as figure (figure.label)}
        {@const [value, unit] = figure.unit === undefined ? unitApart(figure.text) : [figure.text, figure.unit && ` ${figure.unit}`]}
        <div class="obc-fig"><dt>{figure.label}</dt><dd>{#if figure.climb || figure.descent}<Icon name={figure.climb ? 'triangle-up' : 'triangle-down'} />{/if}{value}{#if unit}<small>{unit}</small>{/if}</dd></div>
    {/each}
</dl>

<style>
    .small > :global(.obc-fig) {
        padding: 0 13px;
    }
    .small > :global(.obc-fig:first-child) {
        padding-left: 0;
    }
    .small :global(dd) {
        font-size: 15px;
    }
    .small :global(dd small) {
        font-size: 11px;
    }
    .small :global(dt) {
        font-size: 12px;
    }
    /* On a phone the figures stand in rows of two, or of three when small. */
    @media (max-width: 760px) {
        dl {
            display: grid;
            grid-template-columns: repeat(2, minmax(0, 1fr));
            row-gap: 12px;
        }
        .small {
            grid-template-columns: repeat(3, minmax(0, 1fr));
        }
        /* The first small figure, such as the ends of a part, has a row of its own. */
        .small > :global(.obc-fig:first-child) {
            grid-column: 1 / -1;
        }
        dl:not(.small) > :global(.obc-fig:nth-child(2n + 1)), .small > :global(.obc-fig:nth-child(3n + 2)) {
            padding-left: 0;
            border-left: 0;
        }
    }
</style>
