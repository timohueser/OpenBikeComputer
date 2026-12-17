<script lang="ts">
    import type { Snippet } from 'svelte';
    import { unitApart } from '../settings/format';

    /** Rows on one axis from 0 to 1, with the pointer as a dashed line across the rows and the ticks under them. With a
     * `header`, the rows are a table in a frame: the header bar, then each row with its name, its note and a swatch of
     * its colour on the left, the row, and on the right its `value` at the pointer, or its scale while no pointer is on
     * the rows; the pointer's `chip` stands at the end of the header bar. Without one, the rows are bare, with the chip
     * at the foot of the pointer and the scale after the rows. A row with `open` has its name as a button. With
     * `onpart`, a drag, a drag of a handle of the part, or Shift with an arrow key selects a part of the axis, as an
     * amber tint with ink edges; Escape, or Backspace on the axis, clears it. Without it, the part is only lit, as a
     * quiet tint. On a phone the names stand above their rows, and `corner` stands under the ticks. A row with `grow`
     * takes the free height of a parent that is a flex column. */
    let { rows, ticks, ticksAfter, header, label, pointer, onpointer, chip, part = null, onpart, onclick, corner, marks, describedby }: {
        rows: { label: string; draw: Snippet; height?: number; note?: string; color?: string; scale?: [high: string, low: string]; grow?: boolean;
            /** The value at the pointer, such as "143 bpm". */
            value?: string;
            /** What a click on the name does, and the name of the button, such as "Heart rate, open large". */
            open?: { label: string; run: () => void } }[];
        /** Labels under the rows; the first and the last stay inside the axis. */
        ticks: { at: number; label: string }[];
        /** The ticks follow this many rows; by default they follow every row. */
        ticksAfter?: number;
        /** What stands in the column of the names beside the ticks, such as the name of the axis. */
        corner?: Snippet;
        /** Marks in the row of the ticks, on the axis. */
        marks?: Snippet;
        /** The controls at the start of the header bar. With no row, only the header shows. */
        header?: Snippet;
        /** The name of the axis for the keys, such as "Profile". */
        label: string;
        pointer?: number;
        /** The place of the pointer on the axis, or null when it leaves the rows; `row` is the index of the row under
         * it, null when the keys move it. */
        onpointer: (x: number | null, row?: number | null) => void;
        /** What the pointer is at, such as its distance. */
        chip?: Snippet;
        part?: [number, number] | null;
        onpart?: (part: [number, number] | null) => void;
        /** A click or a tap with no drag, or Enter; `row` as for `onpointer`. Without it, a click clears the part. */
        onclick?: (x: number, row?: number | null) => void;
        /** The id of the text that describes the axis to the keys, such as the numbers of the part. */
        describedby?: string;
    } = $props();

    /** A drag starts after DRAG_PX; a press within HANDLE_PX of an end of the part, or TOUCH_HANDLE_PX for a finger,
     * moves that end. An arrow key moves the pointer by KEY_STEP of the axis. The name of a row up to LOW_PX high, such
     * as the pins, stands at its middle. */
    const DRAG_PX = 4, HANDLE_PX = 8, TOUCH_HANDLE_PX = 20, KEY_STEP = .01, LOW_PX = 28;
    let root = $state<HTMLElement>(), layer = $state<HTMLElement>(), tickRow = $state<HTMLElement>(), lineEnd = $state<number>();
    let down: { x: number; anchor: number; px: number; row?: number; moved: boolean; before: [number, number] | null } | null = null;
    const framed = $derived(!!header);
    const split = $derived(Math.min(rows.length, ticksAfter ?? rows.length));
    const gridRow = (i: number) => i < split ? i + 1 : i + 2;
    /** The end of the part farther from `x`: it stays while the other end moves. */
    const farther = (part: [number, number], x: number) => Math.abs(part[1] - x) < Math.abs(part[0] - x) ? part[0] : part[1];
    const gridRows = $derived.by(() => {
        if (!rows.some(row => row.grow)) return undefined;
        const sizes = rows.map(row => row.grow ? 'minmax(0, 1fr)' : 'auto');
        return [...sizes.slice(0, split), 'auto', ...sizes.slice(split)].join(' ');
    });

    // With rows under the ticks, the pointer line ends on the ticks. The gaps differ on a phone, so the place is measured.
    $effect(() => {
        if (!root || !layer || !tickRow || split === rows.length) return void (lineEnd = undefined);
        const [box, ticksBox, measure] = [layer, tickRow, () => { lineEnd = ticksBox.offsetTop - box.offsetTop; }];
        const observer = new ResizeObserver(measure);
        observer.observe(root);
        return () => observer.disconnect();
    });

    function place(event: PointerEvent) {
        const box = layer!.getBoundingClientRect(), lane = (event.target as Element).closest<HTMLElement>('.lane');
        return { x: (event.clientX - box.left) / box.width, px: event.clientX, row: lane ? Number(lane.dataset.row) : undefined };
    }

    function move(event: PointerEvent) {
        // The corner is beside the axis, or on a phone under it: the pointer on it is at no place of the axis.
        if (!down && (event.target as Element).closest('.corner')) return onpointer(null);
        const { x, px, row } = place(event), clamped = Math.min(1, Math.max(0, x));
        if (down && onpart && (down.moved || Math.abs(px - down.px) >= DRAG_PX)) {
            down.moved = true;
            onpart([Math.min(down.anchor, clamped), Math.max(down.anchor, clamped)]);
        }
        if (down) onpointer(clamped, down.row);
        else onpointer(x >= 0 && x <= 1 ? x : null, row);
    }

    function start(event: PointerEvent) {
        const { x, px, row } = place(event);
        // A button, a link or a panel (`data-panel`) in a lane keeps its own press.
        if (!onpart || x < 0 || x > 1 || event.button || (event.target as Element).closest('button, a, [data-panel]')) return;
        // A press on a handle keeps the end farther from it: a part narrower than two handles moves at either end.
        const width = layer!.getBoundingClientRect().width, zone = event.pointerType === 'touch' ? TOUCH_HANDLE_PX : HANDLE_PX;
        const anchor = part && part.some(end => end > 0 && end < 1 && Math.abs(x - end) * width <= zone) ? farther(part, x) : x;
        down = { x, anchor, px, row, moved: false, before: part };
        (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    }

    // The press moved the focus to the page, and the pointer stayed; the slider takes the focus back, so that its keys
    // act on the part.
    function end() {
        if (down && !down.moved) {
            if (onclick) onclick(down.x, down.row);
            else onpart?.(null);
        }
        if (down) layer?.focus({ preventScroll: true, focusVisible: false } as FocusOptions);
        down = null;
    }

    // The browser took the gesture, as for a scroll: the part is as before the drag.
    function cancel() {
        if (down?.moved) onpart?.(down.before);
        down = null;
    }

    function key(event: KeyboardEvent) {
        const at = pointer ?? 0, step = event.key === 'ArrowRight' ? KEY_STEP : event.key === 'ArrowLeft' ? -KEY_STEP : 0;
        if (event.key === 'Enter') onclick?.(at, null);
        if (event.key === 'Backspace' && part && onpart) onpart(null);
        if (!step) return;
        event.preventDefault();
        const next = Math.min(1, Math.max(0, at + step));
        if (event.shiftKey && onpart) {
            // The end of the part away from the pointer stays.
            const anchor = part ? farther(part, at) : at;
            onpart([Math.min(anchor, next), Math.max(anchor, next)]);
        }
        onpointer(next, null);
    }

    // A menu or a panel that Escape closes first prevents the default, in the capture phase. A window closes at
    // Escape by itself, wherever the focus is: then the part stays.
    function escape(event: KeyboardEvent) {
        if (event.key !== 'Escape' || event.defaultPrevented || !part || !onpart || document.querySelector('dialog:modal')) return;
        if (!(event.target as Element).closest?.('input, select, textarea')) onpart(null);
    }
</script>

<svelte:window onkeydown={escape} />

{#snippet number(text: string)}
    {@const [figure, unit] = unitApart(text)}<span class="figure">{figure}</span>{unit}
{/snippet}

{#snippet grid()}
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="lanes" class:framed class:valued={rows.some(row => row.scale || row.value)} class:bare={rows.every(row => !row.label)} class:grow={!!gridRows}
    style:grid-template-rows={gridRows} bind:this={root} onpointermove={move} onpointerdown={start} onpointerup={end} onpointercancel={cancel}
    onpointerleave={() => { if (!down) onpointer(null); }}>
    {#each rows as row, i (i)}
        {@const last = split < rows.length && i === rows.length - 1}
        {#if row.label}
            <div class="label" class:low={!!row.height && row.height <= LOW_PX} class:tinted={!!row.color} class:last style:grid-row={gridRow(i)}>
                {#if row.color}<i class="swatch" style:background={row.color}></i>{/if}
                {#if row.open}
                    <!-- On one line: a space between the name and the note would show in the text of the label. -->
                    <button type="button" class="open" aria-label={row.open.label} onclick={row.open.run}><span class="name">{row.label}<svg viewBox="0 0 14 14" aria-hidden="true"><path d="M8.5 2H12v3.5M12 2 8 6M5.5 12H2V8.5M2 12l4-4" /></svg></span>{#if row.note}<span class="note">{@render number(row.note)}</span>{/if}</button>
                {:else}
                    <span class="name">{row.label}</span>{#if row.note}<span class="note">{@render number(row.note)}</span>{/if}
                {/if}
            </div>
        {/if}
        <div class="lane" class:last data-row={i} style:grid-row={gridRow(i)} style:height={row.height ? `${row.height}px` : undefined}>{@render row.draw()}</div>
        {#if framed && (row.value || row.scale)}
            <div class="at" class:last style:grid-row={gridRow(i)}>
                {#if row.value}
                    {@const [figure, unit] = unitApart(row.value)}<b>{figure}</b>{unit && ' '}<small>{unit.trim()}</small>
                {:else if row.scale}
                    <span class="scale"><span>{row.scale[0]}</span><span>{row.scale[1]}</span></span>
                {/if}
            </div>
        {:else if row.scale}
            <div class="scale" style:grid-row={gridRow(i)}><span>{row.scale[0]}</span><span>{row.scale[1]}</span></div>
        {/if}
    {/each}
    <!-- Each part has its grid row: the pointer layer covers the rows of the lanes. -->
    {#if corner || framed}<div class="corner" class:mid={split < rows.length} style:--beside={split + 1} style:--under={rows.length + 2}>{@render corner?.()}</div>{/if}
    <div class="ticks" class:mid={split < rows.length} bind:this={tickRow} style:grid-row={split + 1}>
        {@render marks?.()}
        {#each ticks as tick, i (i)}<span style:left={`${tick.at * 100}%`} style:translate={`${-tick.at * 100}%`}>{tick.label}</span>{/each}
    </div>
    <!-- The pointer layer is the slider of the keys: it holds no button. Shift with an arrow grows a part, Enter clicks
         at the pointer. -->
    <div class="over" bind:this={layer} style:grid-row={`1 / span ${split < rows.length ? rows.length + 1 : rows.length}`}
        role="slider" tabindex="0" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round((pointer ?? 0) * 100)} aria-describedby={describedby}
        onkeydown={key} onblur={() => { if (!down) onpointer(null); }}>
        {#if part}
            <!-- An end beyond the shown stretch has no edge and no handle. -->
            <b class="selection" class:quiet={!onpart} class:from={part[0] > 0} class:to={part[1] < 1} style:left={`${part[0] * 100}%`} style:width={`${(part[1] - part[0]) * 100}%`}>
                {#if onpart && part[0] > 0}<span class="handle from"></span>{/if}
                {#if onpart && part[1] < 1}<span class="handle to"></span>{/if}
            </b>
        {/if}
        {#if pointer !== undefined}
            <i class="pointer" style:left={`${pointer * 100}%`} style:bottom={lineEnd === undefined ? undefined : 'auto'}
                style:height={lineEnd === undefined ? undefined : `${lineEnd + 4}px`}>
                {#if chip && !framed}<span class="chip" class:flip={pointer > .7}>{@render chip()}</span>{/if}
            </i>
        {/if}
    </div>
</div>
{/snippet}

{#if framed}
    <div class="obc-frame frame">
        <header>
            {@render header?.()}
            {#if chip && pointer !== undefined}<span class="chip">{@render chip()}</span>{/if}
        </header>
        {#if rows.length}{@render grid()}{/if}
    </div>
{:else if rows.length}
    {@render grid()}
{/if}

<style>
    .frame header {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 6px 12px;
        min-height: 36px;
        padding: 4px 12px;
    }
    .frame header:not(:last-child) {
        border-bottom: 1px solid var(--line);
    }
    .frame .chip {
        margin-left: auto;
        font: 13px/1.3 var(--mono);
        font-variant-numeric: tabular-nums;
        white-space: nowrap;
    }
    .lanes {
        position: relative;
        display: grid;
        grid-template-columns: 72px minmax(0, 1fr);
        column-gap: 16px;
        row-gap: 6px;
        touch-action: pan-y;
        user-select: none;
    }
    .grow {
        flex: 1;
        min-height: 0;
    }
    .over:focus-visible {
        border-radius: 2px;
        outline: 2px solid var(--ink-soft);
        outline-offset: 4px;
    }
    .label {
        grid-column: 1;
        min-width: 0;
        color: var(--ink-soft);
        font-size: 12px;
        line-height: 16px;
    }
    .corner {
        z-index: 3;
        grid-row: var(--beside);
        grid-column: 1;
        height: 16px;
    }
    .valued {
        grid-template-columns: 72px minmax(0, 1fr) max-content;
        row-gap: 8px;
    }
    .bare {
        grid-template-columns: 0 minmax(0, 1fr);
        column-gap: 0;
    }
    .bare.valued {
        grid-template-columns: 0 minmax(0, 1fr) max-content;
    }
    .bare .scale {
        margin-left: 8px;
    }
    /* The name as a button: its box reaches a little beyond the text, and shows under the pointer. */
    .open {
        display: block;
        min-width: 0;
        margin: -3px -6px;
        padding: 3px 6px;
        border: 0;
        border-radius: var(--radius-control);
        background: none;
        color: inherit;
        font: inherit;
        text-align: left;
        pointer-events: auto;
        transition: background-color var(--tint) var(--arrive);
    }
    .name {
        display: flex;
        gap: 5px;
        align-items: center;
    }
    .open svg {
        width: 10px;
        height: 10px;
        fill: none;
        stroke: var(--ink-faint);
        stroke-width: 1.5;
        stroke-linecap: round;
        stroke-linejoin: round;
    }
    .open:hover {
        background: var(--tan-1);
        color: var(--ink);
    }
    .open:hover svg {
        stroke: var(--ink);
    }
    .note {
        display: block;
        font-size: 13px;
        white-space: nowrap;
    }
    .figure {
        font-family: var(--mono);
        font-variant-numeric: tabular-nums;
    }
    /* One place in every row: the highest value at the top of the row, the lowest at its floor. */
    .scale {
        display: flex;
        grid-column: 3;
        flex-direction: column;
        justify-content: space-between;
        margin-left: -8px;
        color: var(--ink-faint);
        font: 11px/13px var(--mono);
        font-variant-numeric: tabular-nums;
        white-space: nowrap;
    }
    /* The margin lets a label of two lines stand in a low row and not stretch it. */
    .low {
        align-self: center;
        margin: -2px 0;
    }
    .lane {
        position: relative;
        grid-column: 2;
        min-width: 0;
    }
    .ticks {
        position: relative;
        grid-column: 2;
        height: 16px;
        color: var(--ink-faint);
        font: 12px/16px var(--mono);
        font-variant-numeric: tabular-nums;
    }
    .ticks span {
        position: absolute;
        white-space: nowrap;
    }
    .over {
        position: relative;
        z-index: 2;
        grid-column: 2;
        pointer-events: none;
    }
    .selection {
        position: absolute;
        top: -4px;
        bottom: -4px;
        background: color-mix(in srgb, var(--amber) 16%, transparent);
    }
    .selection.from:not(.quiet) {
        border-left: 1.5px solid var(--ink);
    }
    .selection.to:not(.quiet) {
        border-right: 1.5px solid var(--ink);
    }
    .quiet {
        background: color-mix(in srgb, var(--amber) 10%, transparent);
    }
    .handle {
        position: absolute;
        top: 50%;
        width: 9px;
        height: 26px;
        margin-top: -13px;
        border: 1.5px solid var(--ink);
        border-radius: 3px;
        background: var(--panel);
        cursor: ew-resize;
        pointer-events: auto;
    }
    .handle.from {
        left: -6px;
    }
    .handle.to {
        right: -6px;
    }
    .pointer {
        position: absolute;
        top: -4px;
        bottom: -4px;
        z-index: 3;
        width: 0;
        border-left: 1.5px dashed var(--ink);
    }
    .pointer > .chip {
        position: absolute;
        top: calc(100% + 2px);
        left: 0;
        z-index: 4;
        padding: 2px 7px;
        border-radius: var(--radius-control);
        background: var(--ink);
        color: var(--panel);
        font: 600 12px/1.4 var(--sans);
        font-variant-numeric: tabular-nums;
        white-space: nowrap;
    }
    .pointer > .flip {
        right: 0;
        left: auto;
    }

    /* The table in a frame: a line under each row, the names on the left and the values on the right. */
    .framed {
        grid-template-columns: 170px minmax(0, 1fr);
        gap: 0;
    }
    .framed.valued {
        grid-template-columns: 170px minmax(0, 1fr) 92px;
    }
    .framed :is(.label, .lane, .at), .framed :is(.ticks, .corner).mid {
        border-bottom: 1px solid var(--line);
    }
    .framed .last {
        border-bottom: 0;
    }
    .framed .label {
        display: flex;
        flex-direction: column;
        justify-content: center;
        margin: 0;
        padding: 0 12px;
        border-right: 1px solid var(--line);
        font-size: 13px;
        line-height: 1.3;
    }
    .framed .label.tinted {
        display: grid;
        grid-template-columns: 10px minmax(0, 1fr);
        column-gap: 8px;
        align-content: center;
        align-items: center;
    }
    .tinted > :not(.swatch) {
        grid-column: 2;
    }
    .framed .name {
        color: var(--ink);
        font-size: 15px;
        font-weight: 700;
    }
    .swatch {
        grid-row: 1;
        width: 10px;
        height: 10px;
        border-radius: 2px;
    }
    .at {
        display: flex;
        grid-column: 3;
        align-items: center;
        justify-content: flex-end;
        gap: 3px;
        padding: 0 8px;
        border-left: 1px solid var(--line);
        white-space: nowrap;
    }
    .at b {
        font: 700 18px/1.2 var(--mono);
        font-variant-numeric: tabular-nums;
    }
    .at small {
        color: var(--ink-soft);
        font: 700 11px var(--mono);
    }
    .at .scale {
        align-self: stretch;
        margin: 8px 0;
    }
    .framed .ticks {
        height: 26px;
    }
    .framed .ticks span {
        top: 5px;
    }
    .framed .corner {
        display: flex;
        align-items: center;
        height: auto;
        padding: 0 12px;
        border-right: 1px solid var(--line);
    }
    .framed :is(.selection, .pointer) {
        top: 0;
        bottom: 0;
    }

    /* The names stand above their rows as captions; the plots take the full width. */
    @media (max-width: 760px) {
        .lanes {
            grid-template-columns: 0 minmax(0, 1fr);
            column-gap: 0;
            row-gap: 22px;
            padding-top: 18px;
        }
        .valued {
            grid-template-columns: 0 minmax(0, 1fr) max-content;
        }
        .scale {
            margin-left: 8px;
        }
        .label {
            z-index: 1;
            display: flex;
            grid-column: 2;
            gap: 8px;
            align-items: center;
            align-self: start;
            margin-top: -18px;
            pointer-events: none;
        }
        .note {
            font-size: 12px;
        }
        .open {
            display: flex;
            gap: 8px;
        }
        .bare {
            padding-top: 0;
        }
        .ticks {
            margin-top: -16px;
        }
        .corner {
            grid-row: var(--under);
            grid-column: 2;
            margin-top: -10px;
        }
        /* In the frame, a caption and the value at its end stand in a band over the row. */
        .framed, .framed.valued {
            grid-template-columns: 0 minmax(0, 1fr);
            row-gap: 0;
            padding-top: 0;
        }
        .framed .lane {
            margin-top: 24px;
        }
        .framed .label, .framed .label.tinted {
            display: flex;
            flex-direction: row;
            justify-content: flex-start;
            align-items: center;
            margin: 0;
            padding: 4px 12px 0;
            border: 0;
        }
        .framed .name {
            font-size: 13px;
        }
        .at {
            z-index: 1;
            grid-column: 2;
            align-self: start;
            padding: 4px 12px 0;
            border: 0;
            pointer-events: none;
        }
        .at b {
            font-size: 13px;
        }
        .at .scale {
            flex-direction: row;
            gap: 6px;
            margin: 0;
        }
        .framed .ticks {
            margin-top: 0;
        }
        .framed .corner {
            margin-top: 0;
            padding: 0 12px 6px;
        }
    }
</style>
