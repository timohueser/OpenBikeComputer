<script lang="ts">
    import Icon from './Icon.svelte';

    /** A check box and its label, with an icon before the label. On, the box is amber, as everything that is on. */
    let { checked = $bindable(false), label, icon, disabled = false, onchange }: {
        checked?: boolean; label: string; icon?: string; disabled?: boolean; onchange?: (checked: boolean) => void;
    } = $props();
</script>

<label>
    <input type="checkbox" bind:checked {disabled} onchange={() => onchange?.(checked)} /><span class="box" aria-hidden="true"><Icon name="check" size={14} /></span>{#if icon}<Icon name={icon} size={16} />{/if}{label}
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
    .box {
        display: grid;
        flex: none;
        place-items: center;
        box-sizing: border-box;
        width: 20px;
        height: 20px;
        border: 1px solid var(--line-strong);
        border-radius: 4px;
        background: var(--key);
        color: var(--on-amber);
        transition: background-color var(--tint) var(--arrive);
    }
    .box :global(svg) {
        visibility: hidden;
    }
    input:checked + .box {
        border-color: var(--amber-deep);
        background: var(--amber);
    }
    input:checked + .box :global(svg) {
        visibility: visible;
    }
    input:checked:disabled + .box {
        border-color: var(--amber-off-line);
        background: var(--amber-off);
    }
    label > :global(svg) {
        flex: none;
        color: var(--ink-soft);
    }
    label:has(input:disabled) {
        cursor: default;
    }
    input:focus-visible + .box {
        outline: 2px solid var(--ink);
        outline-offset: 2px;
    }
</style>
