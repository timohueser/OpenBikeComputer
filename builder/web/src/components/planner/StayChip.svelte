<script lang="ts">
    import { tick } from 'svelte';
    import Check from '../../lib/ui/Check.svelte';
    import Icon from '../../lib/ui/Icon.svelte';
    import { allStay, type Stay } from '../../lib/planner/editor';
    import { stayIcon, stayOptions } from '../../lib/planner/search/presentation';

    let { value, label, onChange, onReset, resetLabel }: {
        value: Stay[];
        /** The accessible name of the chip and its list, before the value. */
        label: string;
        onChange: (kinds: Stay[]) => void;
        onReset?: () => void;
        resetLabel?: string;
    } = $props();

    let expanded = $state(false);
    let root = $state<HTMLDivElement>();
    let trigger: HTMLButtonElement;
    let panel = $state<HTMLDivElement>();
    const chosen = $derived(stayOptions.filter(option => value.includes(option.kind)));
    const text = $derived(chosen.length === allStay.length ? 'All kinds' : chosen.length === 1 ? chosen[0].label : `${chosen[0]?.label} +${chosen.length - 1}`);

    async function toggle() {
        if (expanded) { close(); return; }
        expanded = true;
        await tick();
        panel?.querySelector<HTMLElement>('input:not(:disabled)')?.focus({ preventScroll: true });
    }

    function close() {
        expanded = false;
        trigger?.focus({ preventScroll: true });
    }
</script>

<svelte:window onpointerdown={(event) => { if (expanded && !root?.contains(event.target as Node)) expanded = false; }} />

<!-- The panel is a flex item of the wrapping row around the key, so it takes a full line below it and never overflows a narrow side panel. -->
<div class="stay-chip" bind:this={root}>
    <button bind:this={trigger} type="button" class="obc-key obc-small" aria-label={`${label}: ${text}`} aria-expanded={expanded} onclick={toggle}>
        <Icon name={chosen.length === allStay.length ? 'sliders' : stayIcon(chosen[0]?.kind)} size={14} />{text}
    </button>
    {#if expanded}
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <div class="panel obc-frame" bind:this={panel} role="group" aria-label={label} onkeydown={(event) => { if (event.key === 'Escape') { event.stopPropagation(); close(); } }}>
            {#each stayOptions as option (option.kind)}
                {@const on = value.includes(option.kind)}
                <Check checked={on} label={option.label} icon={stayIcon(option.kind)} disabled={on && value.length === 1}
                    onchange={() => onChange(allStay.filter(k => k === option.kind ? !on : value.includes(k)))} />
            {/each}
            {#if onReset}<button type="button" class="obc-key obc-small reset" onclick={() => { onReset(); close(); }}>{resetLabel}</button>{/if}
        </div>
    {/if}
</div>

<style>
    .stay-chip { display: contents; }
    .panel {
        order: 2;
        flex-basis: 100%;
        display: flex;
        flex-direction: column;
        gap: 10px;
        padding: 12px;
        font-size: 14px;
    }
    .reset { align-self: flex-start; }
</style>
