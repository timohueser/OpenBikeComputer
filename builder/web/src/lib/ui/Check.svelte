<script lang="ts">
    import Icon from './Icon.svelte';

    /** A check box and its label, with an icon before the label. On, the box is amber, as everything that is on. */
    let { checked = $bindable(false), label, icon, disabled = false, onchange }: {
        checked?: boolean; label: string; icon?: string; disabled?: boolean; onchange?: (checked: boolean) => void;
    } = $props();
</script>

<label>
    <input type="checkbox" bind:checked {disabled} onchange={() => onchange?.(checked)} /><span class="obc-box" aria-hidden="true"><Icon name="check" size={14} /></span>{#if icon}<Icon name={icon} size={16} />{/if}{label}
</label>

<style>
    label {
        position: relative;
        display: inline-flex;
        align-items: center;
        gap: 8px;
        font-weight: 600;
        cursor: pointer;
    }
    /* The input stays for the keyboard and the screen reader; the box draws it. */
    input {
        position: absolute;
        width: 1px;
        height: 1px;
        margin: 0;
        opacity: 0;
    }
    label > :global(svg) {
        flex: none;
        color: var(--ink-soft);
    }
    label:has(input:disabled) {
        cursor: default;
    }
</style>
