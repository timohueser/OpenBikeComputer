<!-- The strip of the parts of a trail: a cell in the colour of the trail for each part in the catalog, a grey dashed cell
     for each part that is not, each as wide as its length. Narrow cells make one bar with filled and empty runs. With
     `marked`, that part keeps the full colour and the others are paler. -->
<script lang="ts">
    import { onRouteColor } from '../../lib/planner/route-colors';
    import type { TrailPart } from '../../lib/planner/signed-routes';
    import { stripCells, type Stretch } from './strip';

    let { parts, numbered, color, marked, range, onmove, onpick, loop = false }: {
        parts: TrailPart[]; numbered: boolean; color: string; marked?: number; range?: Stretch; loop?: boolean;
        onmove?: (side: 0 | 1, target: number) => void;
        onpick?: (at: number) => void;
    } = $props();
    let strip: HTMLDivElement;
    let dragging: 0 | 1 | null = null;
    const partName = (i: number) => parts[i].stage ? `Stage ${parts[i].stage}` : `Section ${i + 1}`;

    const pickLabel = (i: number) => `${loop ? 'Start loop at' : 'Select from'} ${partName(i).toLowerCase()}`;

    function drag(event: PointerEvent) {
        if (dragging === null) return;
        const blocks = [...strip.querySelectorAll('.cell')];
        const target = blocks.findIndex(block => event.clientX <= block.getBoundingClientRect().right);
        onmove?.(dragging, target < 0 ? parts.length - 1 : target);
    }

    function step(event: KeyboardEvent, side: 0 | 1) {
        const delta = ['ArrowLeft', 'ArrowDown'].includes(event.key) ? -1 : ['ArrowRight', 'ArrowUp'].includes(event.key) ? 1 : 0;
        if (!delta || !range) return;
        event.preventDefault();
        let target = range[side] + delta;
        while (parts[target]?.missing) target += delta;
        onmove?.(side, target);
    }

    /** The numbers show only when each cell is wide enough for its number. With no numbers, cells under `CELL_PX` on
     * average make the strip one bar with filled and empty runs. */
    const DIGIT_PX = 6, PAD_PX = 4, GAP_PX = 1, JUMP_PX = 8, CELL_PX = 12;
    const cells = $derived(stripCells(parts, numbered));
    let width = $state(0);
    /** The width of the cells: the strip less the gaps between them. */
    const room = $derived(width - GAP_PX * (cells.length - 1) - JUMP_PX * cells.slice(1).filter(cell => cell.jump).length);
    const numbers = $derived(numbered && cells.every(cell => cell.number === undefined || room * cell.share >= PAD_PX + DIGIT_PX * String(cell.number).length));
    const thin = $derived(!numbers && room / cells.length < CELL_PX);
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="strip" class:thin class:editable={!!range} style:--trail={color} style:--on-trail={onRouteColor(color)}
    bind:this={strip} bind:clientWidth={width} style:grid-template-columns={cells.map(c => `minmax(0, ${c.share}fr)`).join(' ')}
    onpointermove={drag} onpointerup={() => dragging = null} onlostpointercapture={() => dragging = null}>
    {#each cells as cell, i (i)}
        <div class="cell" class:missing={cell.missing} class:jump={cell.jump}
            class:pale={range ? i < range[0] || i > range[1] : marked !== undefined && cell.id !== marked}
            style:grid-column={i + 1}>
            {#if onpick && !cell.missing}
                <button type="button" onclick={() => onpick?.(i)} aria-label={pickLabel(i)} title={pickLabel(i)}>
                    {numbers ? cell.number : ''}</button>
            {:else if numbers}{cell.number}{/if}
        </div>
    {/each}
    {#if range}
        {#each [0, 1] as side (side)}
            <span role="slider" tabindex="0" class="handle" class:last={side === 1} style:grid-column={range[side] + 1}
                aria-label={side ? 'End of stretch' : 'Start of stretch'} aria-valuemin={1} aria-valuemax={parts.length}
                aria-valuenow={range[side] + 1} aria-valuetext={partName(range[side])}
                onkeydown={e => step(e, side as 0 | 1)} onpointerdown={e => {
                    if (e.button !== 0) return;
                    dragging = side as 0 | 1;
                    e.currentTarget.setPointerCapture(e.pointerId);
                }}></span>
        {/each}
    {/if}
</div>

<style>
    .strip {
        display: grid;
        gap: 1px;
        grid-template-rows: 22px;
        height: 22px;
    }
    .cell {
        display: grid;
        grid-row: 1;
        place-items: center;
        min-width: 0;
        overflow: hidden;
        border-radius: 3px;
        background: var(--trail);
        color: var(--on-trail);
        font: 600 11px/1 var(--sans);
    }
    .pale {
        opacity: 0.4;
    }
    .missing {
        border: 1px dashed var(--line-strong);
        background: none;
        color: var(--ink-soft);
    }
    .jump:not(:first-child) {
        margin-inline-start: 8px;
    }
    .thin {
        gap: 0;
        overflow: hidden;
        border-radius: 3px;
        background: var(--parchment-2);
    }
    .thin .cell {
        border: 0;
        border-radius: 0;
    }
    .editable { position: relative; margin: 7px 8px; overflow: visible; }
    .cell button { width: 100%; height: 100%; padding: 0; border: 0; background: transparent; color: inherit; font: inherit; cursor: pointer; }
    .cell:focus-within { outline: 2px solid var(--ink); z-index: 2; }
    .handle {
        position: relative; grid-row: 1; justify-self: start; align-self: center; z-index: 1;
        width: 15px; height: 32px; margin-left: -8px; border: 2px solid var(--ink); border-radius: 5px;
        background: var(--panel); cursor: ew-resize; touch-action: none; box-sizing: border-box;
    }
    .handle::after { content: ''; position: absolute; inset: 7px 4px; border-left: 2px solid var(--ink-soft); }
    .handle.last { justify-self: end; margin: 0 -8px 0 0; }
    .handle:focus-visible { z-index: 3; outline: 2px solid var(--ink); outline-offset: 2px; }
</style>
