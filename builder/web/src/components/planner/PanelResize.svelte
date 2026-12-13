<script lang="ts">
    let { value, min, max, axis, label, onResize }: {
        value: number;
        min: number;
        max: number;
        axis: 'x' | 'y';
        label: string;
        /** `byKey` marks a keyboard step. */
        onResize: (value: number, byKey: boolean) => void;
    } = $props();

    let start: { position: number; value: number } | null = null;
    const steps: Record<string, number> = { ArrowLeft: -16, ArrowRight: 16, ArrowUp: 16, ArrowDown: -16 };

    function update(next: number, byKey = false) {
        onResize(Math.round(Math.max(min, Math.min(max, next))), byKey);
    }

    function position(event: PointerEvent) {
        return axis === 'x' ? event.clientX : event.clientY;
    }

    function down(event: PointerEvent) {
        event.preventDefault();
        (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
        start = { position: position(event), value };
    }

    function move(event: PointerEvent) {
        // The profile grows upwards, so a downward drag shrinks it.
        if (start) update(start.value + (position(event) - start.position) * (axis === 'x' ? 1 : -1));
    }

    function key(event: KeyboardEvent) {
        if (event.key in steps) update(value + steps[event.key], true);
        else if (event.key === 'Home') update(min, true);
        else if (event.key === 'End') update(max, true);
        else return;
        event.preventDefault();
    }
</script>

<!-- A focusable separator implements the ARIA window splitter pattern. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
    role="separator"
    tabindex="0"
    aria-label={label}
    aria-orientation={axis === 'x' ? 'vertical' : 'horizontal'}
    aria-valuenow={value}
    aria-valuemin={min}
    aria-valuemax={max}
    class:vertical={axis === 'x'}
    onpointerdown={down}
    onpointermove={move}
    onpointerup={() => start = null}
    onpointercancel={() => start = null}
    onkeydown={key}
></div>

<style>
    /* A hairline between two panels; the grip reaches 4 px to each side of it. */
    div {
        position: relative;
        z-index: 6;
        flex: none;
        height: 1px;
        cursor: row-resize;
        touch-action: none;
        background: var(--line-strong);
        transition: background-color var(--tint) var(--arrive), box-shadow var(--tint) var(--arrive);
    }
    div::before {
        content: "";
        position: absolute;
        inset: -4px 0;
    }
    div:not(.vertical)::after {
        content: "";
        position: absolute;
        left: 50%;
        top: 50%;
        transform: translate(-50%, -50%);
        width: 36px;
        height: 3px;
        border-radius: 2px;
        background: var(--ink-faint);
    }
    .vertical {
        width: 1px;
        height: 100%;
        cursor: col-resize;
        background: var(--line);
    }
    .vertical::before {
        inset: 0 -4px;
    }
    div:hover,
    div:focus-visible {
        outline: none;
        background: var(--ink-soft);
        box-shadow: 0 0 0 1px var(--ink-soft);
    }
</style>
