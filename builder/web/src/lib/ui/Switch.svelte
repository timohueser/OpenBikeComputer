<script lang="ts">
    /** `note` is a second line under the label. It describes the switch; the name of the switch is the label alone. */
    let { checked = $bindable(false), label, note }: { checked?: boolean; label: string; note?: string } = $props();
    const id = $props.id();
</script>

<button type="button" role="switch" aria-checked={checked} aria-labelledby={`${id}-label`} aria-describedby={note ? `${id}-note` : undefined}
    onclick={() => checked = !checked}>
    <span class="label"><span id={`${id}-label`}>{label}</span>{#if note}<small id={`${id}-note`}>{note}</small>{/if}</span>
    <span class="track" aria-hidden="true"><span class="knob"></span></span>
</button>

<style>
    button {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: 12px;
        width: 100%;
        min-height: 32px;
        padding: 0;
        border: 0;
        background: none;
        color: var(--ink);
        font: inherit;
        text-align: left;
        cursor: pointer;
    }
    small {
        display: block;
        color: var(--ink-soft);
        font-size: 13.5px;
        font-weight: 400;
    }
    /* A sunken track and a knob with a ledge; on, the track is amber. */
    .track {
        position: relative;
        flex: none;
        box-sizing: border-box;
        width: 38px;
        height: 22px;
        border: 1px solid var(--line-strong);
        border-radius: 11px;
        background: var(--sunken);
        transition: background-color var(--tint) var(--arrive), border-color var(--tint) var(--arrive);
    }
    .knob {
        position: absolute;
        top: 2px;
        left: 2px;
        box-sizing: border-box;
        width: 16px;
        height: 16px;
        border: 1px solid var(--switch-knob-line);
        border-radius: 50%;
        background: var(--switch-knob);
        box-shadow: 0 1px 0 var(--switch-knob-line);
        transition: transform var(--tint) var(--arrive);
    }
    [aria-checked="true"] .track {
        border-color: var(--amber-deep);
        background: var(--amber);
    }
    [aria-checked="true"] .knob {
        border-color: var(--switch-knob-on-line);
        background: var(--switch-knob-on);
        box-shadow: 0 1px 0 var(--rust);
        transform: translateX(16px);
    }
    @media (prefers-reduced-motion: reduce) {
        .knob { transition: none; }
    }
</style>
