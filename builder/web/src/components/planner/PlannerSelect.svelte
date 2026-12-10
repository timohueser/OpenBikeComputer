<script lang="ts">
    import Icon from '../../lib/ui/Icon.svelte';
    import { drop } from '../../lib/ui/motion';

    let { label, value, options, onChange }: {
        label: string;
        value: string;
        options: { value: string; label: string; icon?: string }[];
        onChange: (value: string) => void;
    } = $props();

    const id = $props.id();
    let root: HTMLDivElement;
    let open = $state(false);
    let active = $state(0);
    let prefix = '';
    let typedAt = 0;
    const selected = $derived(options.findIndex(option => option.value === value));

    function show() {
        if (!options.length) return;
        active = Math.max(0, selected);
        prefix = '';
        open = true;
    }

    function choose(index: number) {
        open = false;
        if (options[index] && options[index].value !== value) onChange(options[index].value);
    }

    function keydown(event: KeyboardEvent) {
        if (event.key === 'Tab' || event.key === 'Escape') {
            if (open && event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); }
            open = false;
            return;
        }
        if (['ArrowDown', 'ArrowUp', 'Home', 'End', 'Enter', ' '].includes(event.key)) {
            event.preventDefault();
            if (!open) { show(); return; }
            if (event.key === 'Enter' || event.key === ' ') choose(active);
            else if (event.key === 'Home') active = 0;
            else if (event.key === 'End') active = options.length - 1;
            else active = Math.max(0, Math.min(options.length - 1, active + (event.key === 'ArrowDown' ? 1 : -1)));
        } else if (event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey) {
            event.preventDefault();
            if (!open) show();
            prefix = (Date.now() - typedAt < 700 ? prefix : '') + event.key.toLowerCase();
            typedAt = Date.now();
            const match = options.findIndex(option => option.label.toLowerCase().startsWith(prefix));
            if (match >= 0) active = match;
        }
    }
</script>

<svelte:window onpointerdown={(event) => { if (!root.contains(event.target as Node)) open = false; }} onblur={() => open = false} />

<div class="selector" class:open bind:this={root}>
    <button type="button" class="trigger obc-key obc-small" role="combobox" aria-label={label} aria-expanded={open}
        aria-controls={`${id}-options`} aria-haspopup="listbox" aria-activedescendant={open ? `${id}-${active}` : undefined}
        onclick={() => open ? open = false : show()} onkeydown={keydown} onblur={() => open = false}>
        <span class="label">{#if options[selected]?.icon}<Icon name={options[selected].icon} size={16} />{/if}{options[selected]?.label ?? value}</span><Icon name="down" size={14} />
    </button>
    {#if open}
        <div class="options obc-float" id={`${id}-options`} role="listbox" aria-label={label} in:drop>
            {#each options as option, index (option.value)}
                <button type="button" role="option" id={`${id}-${index}`} tabindex="-1" aria-selected={option.value === value}
                    class:active={index === active} onpointermove={() => active = index}
                    onmousedown={(event) => event.preventDefault()} onclick={() => choose(index)}>
                    <span class="label">{#if option.icon}<Icon name={option.icon} size={18} />{/if}{option.label}</span>
                    {#if option.value === value}<Icon name="check" size={16} />{/if}
                </button>
            {/each}
        </div>
    {/if}
</div>

<style>
    .label { display: inline-flex; align-items: center; gap: 8px; min-width: 0; }
    .label :global(svg) { flex: none; }
    .selector { position: relative; flex: none; min-width: 0; }
    .selector.open { z-index: 40; }
    .trigger { justify-content: flex-start; width: 100%; }
    .trigger > :global(svg) { margin-left: auto; color: var(--ink-faint); }
    /* As the menu of a key: rows on the panel, the one under the pointer or the keys tinted. */
    .options { position: absolute; top: calc(100% + 6px); left: 0; min-width: max(100%, 180px); padding: 4px; }
    .options button { display: flex; align-items: center; justify-content: space-between; gap: 20px; width: 100%; min-height: 36px; padding: 0 10px; border: 0; border-radius: 3px; background: none; color: var(--ink); font: 600 15px var(--sans); text-align: left; white-space: nowrap; cursor: pointer; transition: background-color var(--tint) var(--arrive); }
    .options button.active { background: var(--tan-1); }
</style>
