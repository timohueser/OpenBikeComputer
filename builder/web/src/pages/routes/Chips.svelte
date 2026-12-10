<!-- The filters of the search of the Routes page, as small keys. A free filter is a quiet key that offers its options; a
     set one is down and shows its value, with a cross that removes it at once. Each key opens its menu. A choice in the
     menu, a removal and Escape give the focus back to the filter's key. -->
<script lang="ts">
    import { bikes } from '../../lib/library/records';
    import { tick } from 'svelte';
    import Icon from '../../lib/ui/Icon.svelte';
    import { drop } from '../../lib/ui/motion';
    import { ridingProfiles } from '../../lib/planner/riding-profiles';
    import { heightUnit } from '../../lib/settings/format';
    import { settings } from '../../lib/settings/settings.svelte';
    import { rangeText, type Box, type Chips, type Range } from './filter';
    import PlaceSearch from './PlaceSearch.svelte';
    import RangeSlider from './RangeSlider.svelte';

    type Key = keyof Chips;
    let { chips = $bindable(), view, keys, fixed = [], years = [], grades = [], values }: {
        chips: Chips;
        view?: Box;
        /** The chips to offer, in this order. */
        keys: Key[];
        /** The chips that cannot be removed. */
        fixed?: Key[];
        /** The options of the year chip. */
        years?: number[];
        /** The names of the grades of the grade chip, the easiest first. */
        grades?: string[];
        /** The value of each item that the other chips keep, in the units of the rider, for the bars of a slider. */
        values: (key: 'length' | 'climb') => number[];
    } = $props();

    const NAMES: Record<Key, string> = { bike: 'Bike', place: 'Place', length: 'Length', climb: 'Climb', days: 'Days', year: 'Year', grade: 'Grade', shape: 'Shape' };
    const DAYS: { value: Range; label: string }[] = [
        { value: [1, 2], label: 'One day' }, { value: [2, 5], label: '2 to 4 days' }, { value: [5, Infinity], label: '5 days or more' },
    ];
    const SHAPES: { value: Chips['shape']; label: string }[] = [{ value: 'loop', label: 'Loop' }, { value: 'one-way', label: 'One way' }];

    let open = $state<Key | null>(null);
    let root = $state<HTMLElement>();

    /** A value in the units of the rider, with its unit and at most one decimal: "40 km", "12.3 km", "1,500 m". */
    const show = (key: 'length' | 'climb') => (value: number) =>
        `${value.toLocaleString('en', { maximumFractionDigits: 1 })}\u00a0${key === 'length' ? settings.units : heightUnit()}`;
    const rangeLabel = (key: 'length' | 'climb', range: Range) => rangeText(range, show(key));

    function options(key: 'bike' | 'days' | 'year' | 'grade' | 'shape'): { value: Chips[Key]; label: string }[] {
        if (key === 'bike') return bikes.map(bike => ({ value: bike, label: ridingProfiles[bike].label }));
        if (key === 'days') return DAYS;
        if (key === 'shape') return SHAPES;
        if (key === 'grade') return grades.map((name, grade) => ({ value: grade, label: `Up to ${name}` }));
        return years.map(year => ({ value: year, label: String(year) }));
    }

    function label(key: Key): string {
        const value = chips[key];
        if (key === 'place') return chips.place!.name;
        if (key === 'length' || key === 'climb') return rangeLabel(key, value as Range);
        return options(key).find(option => JSON.stringify(option.value) === JSON.stringify(value))?.label ?? NAMES[key];
    }

    // The set chips come first, each group in the order of `keys`. A chip does not move while a menu is open.
    let ordered = $state<Key[]>([]);
    $effect.pre(() => {
        if (open === null) ordered = [...keys.filter(key => chips[key] !== undefined), ...keys.filter(key => chips[key] === undefined)];
    });

    function put(key: Key, value: Chips[Key] | undefined) {
        const next: Chips = { ...chips };
        if (value === undefined) delete next[key];
        else Object.assign(next, { [key]: value });
        chips = next;
    }

    /** The first key of a filter opens its menu: the value of a set filter, or the name of a free one. A set filter and a
     * free one have different keys, so the focus waits for the new key. */
    const focusKey = (key: Key) => tick().then(() => root?.querySelector<HTMLElement>(`[aria-label="${NAMES[key]}"] button`)?.focus());

    function choose(key: Key, value: Chips[Key] | undefined) {
        put(key, value);
        open = null;
        void focusKey(key);
    }

    // In the capture phase, as in `Menu.svelte`, so that Escape closes the menu before anything under it.
    function escape(event: KeyboardEvent) {
        if (!open || event.key !== 'Escape') return;
        event.preventDefault();
        const key = open;
        open = null;
        void focusKey(key);
    }
</script>

<!-- A key changes the open menu itself, before the click reaches the window. -->
<svelte:window onclick={event => { if (open && !(event.target as Element).closest?.('.chips')) open = null; }} onkeydowncapture={escape} />

<div class="chips" bind:this={root}>
    {#each ordered as key (key)}
        {@const set = chips[key] !== undefined}
        {@const removable = set && !fixed.includes(key)}
        <div class="chip" class:set class:open={open === key} role="group" aria-label={NAMES[key]}>
            <!-- A set filter is one key with the cross in its right end: two buttons, joined. -->
            <span class:obc-join={removable}>
                <button type="button" class="obc-key obc-small" class:obc-quiet={!set} class:obc-down={set} aria-expanded={open === key}
                    onclick={() => open = open === key ? null : key}>
                    {#if !set}<Icon name="plus" size={14} />{NAMES[key]}{:else}{label(key)}{#if !removable}<Icon name="down" size={14} />{/if}{/if}
                </button>{#if removable}<button type="button" class="obc-key obc-small obc-down cross" aria-label={`Remove ${NAMES[key].toLowerCase()}`}
                    onclick={() => choose(key, undefined)}><Icon name="close" size={14} /></button>{/if}
            </span>
            <!-- Only the open menu is drawn, so only the open slider reads its values, and it takes its scale as it opens. -->
            {#if open === key}
                <div class="menu obc-float" in:drop out:drop={{ leave: true }}>
                    {#if key === 'place'}
                        <PlaceSearch {view} label="Place" placeholder="Town, region or lake" autofocus
                            onchoose={place => choose('place', { name: place.name, kind: place.kind, box: place.box })} />
                    {:else if key === 'length' || key === 'climb'}
                        <RangeSlider values={values(key)} range={chips[key]} onchange={range => put(key, range)} label={NAMES[key]} format={show(key)} />
                    {:else}
                        {#each options(key) as option (option.label)}
                            <button type="button" aria-pressed={set && label(key) === option.label} onclick={() => choose(key, option.value)}>{option.label}</button>
                        {/each}
                    {/if}
                </div>
            {/if}
        </div>
    {/each}
</div>

<style>
    .chips {
        display: flex;
        flex-wrap: wrap;
        gap: 4px 0;
        margin: 8px 0 6px;
    }
    .chip {
        position: relative;
    }
    /* A set filter keeps a gap to the next key. */
    .set {
        margin-right: 4px;
    }
    .cross {
        width: 32px;
        padding: 0;
    }
    .obc-key.obc-quiet {
        color: var(--ink-soft);
        font-size: 13px;
    }
    .menu {
        position: absolute;
        z-index: 5;
        top: calc(100% + 6px);
        left: 0;
        display: flex;
        flex-direction: column;
        min-width: 190px;
        padding: 4px;
    }
    /* A menu that leaves follows a key that is up, and takes no click. */
    .chip:not(.open) > .menu {
        pointer-events: none;
    }
    .menu button {
        display: flex;
        flex-direction: column;
        justify-content: center;
        min-height: 36px;
        padding: 4px 10px;
        border: 0;
        border-radius: 3px;
        background: none;
        color: var(--ink);
        font-weight: 600;
        text-align: left;
        white-space: nowrap;
        transition: background-color var(--tint) var(--arrive);
    }
    .menu button:hover, .menu [aria-pressed="true"] {
        background: var(--tan-1);
    }
    /* On a phone a menu starts at the left of the row, so that it stays on the screen under a key at the right. */
    @media (max-width: 760px) {
        .chips {
            position: relative;
        }
        .chip {
            position: static;
        }
    }
</style>
