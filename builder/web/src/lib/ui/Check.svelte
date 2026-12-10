<script lang="ts">
    import Icon from './Icon.svelte';

    /** A check box and its label. On, the box is amber, as everything that is on. */
    let { checked = $bindable(false), label }: { checked?: boolean; label: string } = $props();
</script>

<label>
    <input type="checkbox" bind:checked />
    <span class="box" aria-hidden="true"><Icon name="check" size={14} /></span>{label}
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
        background: var(--panel);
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
    input:focus-visible + .box {
        outline: 2px solid var(--ink);
        outline-offset: 2px;
    }
</style>
