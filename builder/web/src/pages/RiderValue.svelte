<script lang="ts">
    import type { RiderValue } from '../lib/settings/settings.svelte';
    import type { Zone } from '../lib/settings/zones';

    let { id, label, unit, value, range, zones, onSet }: {
        id: string;
        label: string;
        unit: string;
        value: RiderValue | null;
        range: { min: number; max: number };
        zones: (limit: number) => Zone[];
        onSet: (value: number | null) => void;
    } = $props();

    // The value while the rider types; the store gets it on `change`.
    let draft = $state<number | null>(null);
    let field: HTMLInputElement;
    const shown = $derived(draft ?? value?.value ?? null);
    const day = (at: number) => new Date(at * 1000).toLocaleDateString('en-GB', { day: 'numeric', month: 'short' });
    const list = $derived(shown === null ? [] : zones(shown).map((zone, i, all) => ({
        ...zone,
        range: i === 0 ? `≤ ${zone.to}` : i === all.length - 1 ? `≥ ${zone.from}` : `${zone.from}–${zone.to}`,
    })));

    function typed() {
        const n = Number(field.value);
        draft = field.value !== '' && !field.validity.badInput && n >= range.min && n <= range.max ? Math.round(n) : null;
    }

    // An entry that the browser cannot read as a number also has an empty value: it keeps the stored value.
    function changed() {
        draft = null;
        if (!field.validity.badInput) {
            const n = Number(field.value);
            onSet(field.value === '' ? null : Math.min(Math.max(Math.round(n), range.min), range.max));
        }
        field.value = String(value?.value ?? '');
    }
</script>

<!-- A click anywhere on the value focuses its field; the keyboard reaches the field with Tab. -->
<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="block" onclick={event => { if (event.target !== field) field.focus(); }}>
    <div class="head">
        <div>
            <label for={id}><strong>{label}</strong></label>
            {#if value?.device}<p id={`${id}-from`}>From the OpenBikeComputer, with the track of {day(value.at)}</p>{/if}
        </div>
        <span class="obc-field value">
            <input bind:this={field} {id} type="number" inputmode="numeric" min={range.min} max={range.max} placeholder="–"
                aria-describedby={[`${id}-unit`, value?.device ? `${id}-from` : ''].join(' ').trim()}
                value={shown ?? ''} oninput={typed} onchange={changed} />
            <span class="unit" id={`${id}-unit`}>{unit}</span>
        </span>
    </div>
    {#if shown === null}
        <p class="empty">Set a value to see your zones.</p>
    {:else}
        <ul class="zones" aria-label={`${label} zones`}>
            {#each list as zone, i (zone.name)}
                <li style:--zone={`var(--zone-${i + 1})`}><span class="bar"></span><small><b>{zone.name}</b> {zone.range}</small></li>
            {/each}
        </ul>
    {/if}
</div>

<style>
    .block {
        padding: 13px 0;
        border-top: 1px solid var(--line);
        cursor: text;
    }
    .head {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: 16px;
    }
    label {
        cursor: text;
    }
    p {
        margin: 2px 0 0;
        color: var(--ink-soft);
        font-size: 13px;
    }
    /* A small field: the number and its unit in figures. */
    .value {
        flex: none;
        gap: 6px;
        height: 34px;
        padding: 0 10px;
        color: var(--ink);
        font: 700 15px/1 var(--mono);
    }
    .unit {
        color: var(--ink-soft);
        font-size: 12px;
        font-weight: 400;
    }
    .value input {
        flex: none;
        width: 3ch;
        font-variant-numeric: tabular-nums;
        text-align: right;
        appearance: textfield;
    }
    input::-webkit-inner-spin-button,
    input::-webkit-outer-spin-button {
        appearance: none;
        margin: 0;
    }
    .empty {
        margin-top: 6px;
    }
    /* One bar of the five zones, and under each its name and its range. */
    .zones {
        display: flex;
        margin: 10px 0 0;
        padding: 0;
        list-style: none;
    }
    .zones li {
        flex: 1 1 0;
        min-width: 0;
    }
    .bar {
        display: block;
        height: 8px;
        background: var(--zone);
    }
    .zones li:first-child .bar { border-radius: 2px 0 0 2px; }
    .zones li:last-child .bar { border-radius: 0 2px 2px 0; }
    small {
        display: block;
        margin-top: 4px;
        overflow: hidden;
        color: var(--ink-soft);
        font: 12px/1.3 var(--mono);
        font-variant-numeric: tabular-nums;
        white-space: nowrap;
        text-overflow: ellipsis;
    }
    small b {
        display: block;
        color: var(--ink);
        font-weight: 700;
    }
</style>
