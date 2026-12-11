<script lang="ts">
    import { areaRows, nameOf, type Area, type Areas } from "../../lib/data/areas";
    import Icon from "../../lib/ui/Icon.svelte";

    // The list of areas of Bake in a field: typing opens the matches, and a pick chooses the area.
    let { areas, chosen, choose }: { areas: Areas | null; chosen: Area | null; choose: (area: Area) => void } = $props();

    let query = $state("");
    let open = $state(false);
    let active = $state(0);
    const rows = $derived(areas && open ? areaRows(query, areas).slice(0, 12) : []);
    const shown = $derived(!chosen ? "" : chosen.flag === "--box" ? `Box ${chosen.value}` : nameOf(chosen.value, areas));

    function pick(area: Area) {
        open = false;
        query = "";
        choose(area);
    }
    function keys(event: KeyboardEvent) {
        if (event.key === "ArrowDown") active = Math.min(active + 1, rows.length - 1);
        else if (event.key === "ArrowUp") active = Math.max(active - 1, 0);
        else if (event.key === "Enter" && rows[active]) pick(rows[active].area);
        else if (event.key === "Escape") open = false;
        else return;
        event.preventDefault();
    }
</script>

<div class="combo">
    <span class="field">
        <Icon name="search" size={16} />
        <input
            type="search"
            role="combobox"
            aria-label="Area"
            aria-expanded={rows.length > 0}
            aria-controls="area-options"
            aria-autocomplete="list"
            aria-activedescendant={rows[active] ? `area-option-${active}` : undefined}
            placeholder={areas ? shown || "Country, region or saved area" : "Reading the areas…"}
            disabled={!areas}
            class:filled={!!shown}
            bind:value={query}
            onfocus={() => (open = true)}
            onblur={() => (open = false)}
            oninput={() => ((open = true), (active = 0))}
            onkeydown={keys}
        />
        <Icon name="down" size={16} />
    </span>
    {#if rows.length}
        <ul id="area-options" class="options" role="listbox" aria-label="Areas">
            {#each rows as row, i (row.area.value)}
                <!-- The input keeps the focus: an option is chosen with the arrows and Enter, or a press. -->
                <!-- svelte-ignore a11y_click_events_have_key_events -->
                <li id="area-option-{i}" role="option" aria-selected={i === active} onmousedown={(event) => (event.preventDefault(), pick(row.area))}>
                    <span>{row.name}</span>
                    {#if row.detail}<span class="soft">{row.detail}</span>{/if}
                </li>
            {/each}
        </ul>
    {/if}
</div>

<style>
    .combo {
        position: relative;
        width: min(340px, 100%);
    }
    .field {
        display: flex;
        align-items: center;
        gap: 8px;
        padding: 0 12px;
        background: var(--panel);
        border: 1px solid var(--line-strong);
        border-radius: 8px;
        color: var(--ink-soft);
    }
    .field:focus-within {
        border-color: var(--ink-faint);
        box-shadow: 0 0 0 3px color-mix(in srgb, var(--amber) 35%, transparent);
    }
    input {
        flex: 1;
        min-width: 0;
        min-height: 40px;
        padding: 0;
        border: 0;
        background: none;
        color: var(--ink);
    }
    input:focus-visible {
        outline: none;
    }
    /* The chosen area reads as the value of the field until the person types. */
    input.filled::placeholder {
        color: var(--ink);
        font-weight: 600;
        opacity: 1;
    }
    .options {
        position: absolute;
        top: calc(100% + 6px);
        left: 0;
        right: 0;
        z-index: 3;
        margin: 0;
        padding: 6px;
        list-style: none;
        background: var(--panel);
        border: 1px solid var(--line-strong);
        border-radius: 8px;
        box-shadow: var(--shadow);
    }
    li {
        display: flex;
        flex-direction: column;
        padding: 7px 10px;
        border-radius: 6px;
        cursor: pointer;
    }
    li[aria-selected="true"],
    li:hover {
        background: var(--parchment-2);
    }
    li .soft {
        font-size: 12.5px;
        line-height: 18px;
    }
</style>
