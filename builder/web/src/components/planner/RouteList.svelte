<!-- The points of a route of one day, in route order. A row moves by its grip, past the start and the finish too: the rows
     give way while it is dragged, and the first row is the start and the last the finish. The selected row moves with the
     arrow keys. A row has a pen to rename its point and a bin to remove it, which show while the pointer is on the row, and
     on the selected row. -->
<script lang="ts">
    import { tick } from 'svelte';
    import Icon from '../../lib/ui/Icon.svelte';
    import { curve, speed, still } from '../../lib/ui/motion';
    import RouteRow, { hint, stopSign } from './RouteRow.svelte';
    import { visitNumbers, type RoutePoint } from '../../lib/planner/editor';
    import { sleepIcon } from '../../lib/planner/search/presentation';
    import { formatAlong } from '../../lib/settings/format';

    let { stops, onInspect, onReorder, onRename, onRemove, measured = true, loop = false, multi = false, selectedId = null, hoveredId = null, onHover }: {
        selectedId?: string | null;
        hoveredId?: string | null;
        /** The route returns to the start, which is its last row too. */
        loop?: boolean;
        /** A trip of more days, which shows this list while it has no line: its nights are no visits. */
        multi?: boolean;
        onHover?: (id: string | null) => void;
        measured?: boolean;
        stops: { point: RoutePoint; distance: number }[];
        onInspect: (point: RoutePoint) => void;
        onReorder: (id: string, offset: number) => void;
        onRename: (id: string, label: string) => void;
        onRemove: (id: string) => void;
    } = $props();

    const listed = $derived(stops.filter(stop => stop.point.kind !== 'via'));
    const last = $derived(listed.length - 1);
    // The closing row of a loop is the start again and does not move.
    const movable = $derived(loop ? last : listed.length);
    const sortable = $derived(movable >= 3);
    let list: HTMLOListElement;
    let announcement = $state('');
    let editing = $state<string | null>(null);
    // The row that the hand holds: `tops` and `heights` are measured at the press, `delta` is how far the pointer went.
    let drag = $state<{ id: string; from: number; pointer: number; y: number; delta: number; lifted: boolean; tops: number[]; heights: number[] } | null>(null);
    let landing = $state<string | null>(null);

    /** The order of the movable rows while one is dragged: the dragged row sits where its top passed the middle of a row. */
    const order = $derived.by(() => {
        if (!drag?.lifted) return null;
        const { from, tops, heights, delta } = drag, top = tops[from] + delta, bottom = top + heights[from];
        const at = tops.slice(0, movable).filter((t, j) => j !== from && (j < from ? top >= t + heights[j] / 2 : bottom > t + heights[j] / 2)).length;
        const rest = [...Array(movable).keys()].filter(j => j !== from);
        rest.splice(at, 0, from);
        return rest;
    });

    function rows() {
        return [...list.children].filter(row => !row.classList.contains('hint')) as HTMLElement[];
    }

    /** Runs `change`, and glides each row from where it was to where the change puts it. */
    async function glide(change: () => void) {
        const before = new Map(rows().map(row => [row, row.getBoundingClientRect().top]));
        change();
        await tick();
        if (still()) return;
        for (const row of rows()) {
            const shift = (before.get(row) ?? NaN) - row.getBoundingClientRect().top;
            if (shift) row.animate?.([{ transform: `translateY(${shift}px)` }, { transform: 'none' }], { duration: speed.open, easing: curve(row, '--travel') });
        }
    }

    function move(id: string, offset: number) {
        const from = listed.findIndex(stop => stop.point.id === id), to = from + offset;
        if (from < 0 || from >= movable || to < 0 || to >= movable) return;
        announcement = `${listed[from].point.label} moved to place ${to + 1} of ${movable}.`;
        void glide(() => onReorder(id, offset));
    }

    function startDrag(event: PointerEvent, id: string, from: number) {
        if (event.button !== 0 || !sortable || drag) return;
        event.preventDefault();
        editing = null;
        const shown = rows();
        drag = { id, from, pointer: event.pointerId, y: event.clientY, delta: 0, lifted: false,
            tops: shown.map(row => row.offsetTop), heights: shown.map(row => row.offsetHeight) };
    }

    function dragMove(event: PointerEvent) {
        if (!drag || event.pointerId !== drag.pointer) return;
        const delta = event.clientY - drag.y;
        if (!drag.lifted && Math.abs(delta) < 4) return;
        drag.lifted = true;
        // The row goes a little past the first and the last place, no further.
        const { from, tops, heights } = drag, floor = tops[movable - 1] + heights[movable - 1] - heights[from];
        drag.delta = Math.max(tops[0] - tops[from] - 10, Math.min(floor - tops[from] + 10, delta));
    }

    function endDrag(commit: boolean) {
        if (!drag) return;
        const { id, from, lifted } = drag, to = order?.indexOf(from) ?? from;
        if (!lifted) { drag = null; return; }
        if (commit && to !== from) announcement = `${listed[from].point.label} moved to place ${to + 1} of ${movable}.`;
        // The row keeps its outline while it settles.
        landing = id;
        setTimeout(() => { if (landing === id) landing = null; }, still() ? 0 : speed.open);
        void glide(() => {
            if (commit && to !== from) onReorder(id, to - from);
            drag = null;
        });
    }

    /** The place of row `index` in the order that the drag shows. */
    const placeOf = (index: number) => index < movable ? order?.indexOf(index) ?? index : index;

    /** How far row `index` stands from its own place while a row is dragged. */
    function shift(index: number): number {
        if (!drag || !order || index >= movable) return 0;
        if (index === drag.from) return drag.delta;
        const place = order.indexOf(index);
        return order.slice(0, place).reduce((top, j) => top + drag!.heights[j], drag.tops[0]) - drag.tops[index];
    }

    function sign(point: RoutePoint, index: number) {
        const place = placeOf(index);
        return place === 0 ? 'start' : (loop ? index === last : place === last) ? 'finish' : multi && point.kind === 'night' ? 'night' : stopSign(point);
    }

    // While a row is dragged, the numbers follow the order that the drag shows.
    const numbers = $derived(visitNumbers((order ? [...order, ...loop ? [order[0]] : []] : [...listed.keys()]).map(i => listed[i].point), multi));

    function save(id: string, field: HTMLInputElement) {
        if (editing !== id) return;
        editing = null;
        const label = field.value.trim(), point = listed.find(stop => stop.point.id === id)?.point;
        if (label && point && label !== point.label) onRename(id, label);
    }

    // The keys move and remove the selected point, unless a field, a control of its own or the map takes them.
    function key(event: KeyboardEvent) {
        if (event.key === 'Escape' && drag) { endDrag(false); return; }
        const target = event.target as HTMLElement;
        if (drag || editing || event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey
            || target.closest?.('input, textarea, select, [contenteditable="true"], .maplibregl-canvas')) return;
        const index = listed.findIndex(stop => stop.point.id === selectedId);
        if (index < 0 || index >= movable) return;
        if (event.key === 'ArrowUp' || event.key === 'ArrowDown') {
            event.preventDefault();
            if (sortable) move(selectedId!, event.key === 'ArrowUp' ? -1 : 1);
        } else if (event.key === 'Delete' || event.key === 'Backspace') {
            event.preventDefault();
            onRemove(selectedId!);
        }
    }
</script>

<svelte:window onkeydown={key} onpointermove={dragMove} onpointerup={(event) => { if (event.pointerId === drag?.pointer) endDrag(true); }}
    onpointercancel={() => endDrag(false)} onblur={() => endDrag(false)} />
<svelte:document onselectstart={(event) => { if (drag?.lifted) event.preventDefault(); }} />

<ol class={['route', { sorting: drag?.lifted }]} bind:this={list}
    style={order && drag ? `--line-top: ${drag.heights[order[0]] / 2}px; --line-bottom: ${16 + drag.heights[loop ? last : order[movable - 1]] / 2}px` : undefined}>
    {#each listed as { point, distance }, index (index === last && loop ? 'end' : point.id)}
        {@const closing = loop && index === last}
        {@const own = !closing}
        <RouteRow sign={sign(point, index)} icon={sleepIcon(point.placeKind)} number={closing ? undefined : numbers.get(point.id)} label={closing && order ? listed[order[0]].point.label : point.label}
            along={index === 0 ? 'Start' : measured ? formatAlong(distance * 1000) : index === last ? 'Finish' : ''}
            lit={hoveredId === point.id} onclick={() => onInspect(point)} onHover={on => onHover?.(on ? point.id : null)}
            class={{ selected: own && selectedId === point.id, editing: editing === point.id,
                dragging: drag?.lifted && drag.id === point.id && own || landing === point.id && own,
                first: placeOf(index) === 0, last: closing || !loop && placeOf(index) === last }}
            style={`transform: translateY(${shift(index)}px)`}>
            {#if own}
                {#if editing === point.id}
                    <input class="rename" aria-label="Point name" value={point.label} enterkeyhint="done"
                        {@attach field => { field.focus(); field.select(); }}
                        onkeydown={(event) => {
                            if (event.key === 'Enter') save(point.id, event.currentTarget);
                            if (event.key === 'Escape') { event.stopPropagation(); editing = null; }
                        }}
                        onblur={(event) => save(point.id, event.currentTarget)} />
                {:else}
                    <span class="tools">
                        <button type="button" class="pen" aria-label={`Rename ${point.label}`} title="Rename" onclick={() => editing = point.id}><Icon name="pencil" size={16} /></button>
                        <button type="button" class="bin" aria-label={`Remove ${point.label}`} title="Remove" onclick={() => onRemove(point.id)}><Icon name="trash" size={16} /></button>
                    </span>
                {/if}
                {#if sortable}
                    <button type="button" class="handle" aria-label={`Move ${point.label}`} title="Drag to move"
                        onpointerdown={(event) => startDrag(event, point.id, index)}><Icon name="grip" size={18} /></button>
                {/if}
            {/if}
        </RouteRow>
        {#if index === 0 && last === 1}<RouteRow {...hint} />{/if}
    {/each}
</ol>
<span class="visually-hidden" role="status">{announcement}</span>

<style>
    .route {
        position: relative;
        margin: 0;
        padding: 0 12px 16px 10px;
        list-style: none;
    }
    /* While a row is dragged, a line under the rows joins the first sign and the last, where a row has left its place. */
    .route.sorting::before {
        content: "";
        position: absolute;
        left: 28px;
        top: var(--line-top);
        bottom: var(--line-bottom);
        width: 3px;
        background: var(--route);
    }
    /* Each row is a layer of its own, so a dragged row lifts over the signs and the line of the others. The 6 px at its left
       keep the frame of the selected row off the sign. */
    .route > :global(li) {
        --row: transparent;
        z-index: 0;
        grid-template-columns: minmax(0, 1fr) 24px;
        padding-left: 6px;
        border-radius: var(--radius-control);
        background: var(--row);
        transition: background-color var(--tint) var(--arrive);
    }
    .route > :global(li.hint) { grid-template-columns: minmax(0, 1fr); }
    .route.sorting > :global(li) { transition: transform var(--open) var(--travel); }
    .route.route > :global(li)::before { left: 18px; top: 0; bottom: 0; }
    .route.route > :global(li.first)::before { top: 50%; }
    .route.route > :global(li.last)::before { bottom: 50%; }
    .route > :global(li) > :global(button.stop) { grid-column: 1; grid-row: 1; background: none; }
    .route > :global(li) :global(.along) { min-width: 64px; transition: opacity var(--tint) var(--arrive); }
    .route > :global(li:has(> .highlighted)), .route:not(.sorting) > :global(li:hover) { --row: var(--tan-1); }
    .route > :global(li.selected) { --row: var(--tan-1); box-shadow: inset 0 0 0 1.5px var(--ink); }
    /* What floats has an ink outline. */
    .route.route > :global(li.dragging) { z-index: 3; --row: var(--panel); box-shadow: none; outline: 1.5px solid var(--ink); transition: none; }
    .route > :global(li.dragging)::before { display: none; }
    :global(html:has(.route.sorting)), :global(html:has(.route.sorting) *) { cursor: grabbing; }
    .tools button, .handle {
        display: grid;
        place-items: center;
        padding: 0;
        border: 0;
        border-radius: var(--radius-control);
        background: none;
        font: inherit;
    }
    .handle { position: relative; z-index: 3; grid-column: 2; grid-row: 1; width: 24px; height: 36px; color: var(--ink-faint); cursor: grab; touch-action: none; }
    .handle:hover { background: var(--tan-2); color: var(--ink-soft); }
    /* The pen and the bin take the place of the distance, on the colour of the row. */
    .tools {
        position: absolute;
        z-index: 3;
        right: 30px;
        top: 0;
        bottom: 0;
        height: 28px;
        margin: auto 0;
        display: flex;
        border-radius: var(--radius-control);
        background: var(--row);
        box-shadow: -6px 0 0 var(--row);
        opacity: 0;
        pointer-events: none;
        transition: opacity var(--tint) var(--arrive);
    }
    .tools button { width: 28px; height: 28px; color: var(--ink-soft); cursor: pointer; }
    .tools button:hover { background: var(--tan-2); }
    .tools .bin { color: var(--coral); }
    :global(li:is(.selected, :focus-within)) .tools { opacity: 1; pointer-events: auto; }
    .route:not(.sorting) > :global(li:is(.selected, :focus-within):has(.tools) .along) { opacity: 0; }
    @media (hover: hover) {
        :global(li:hover) .tools { opacity: 1; pointer-events: auto; }
        .route:not(.sorting) > :global(li:hover:has(.tools) .along) { opacity: 0; }
    }
    .route.sorting .tools { opacity: 0; pointer-events: none; }
    /* The field of a new name stands over the name and the distance. */
    .rename {
        position: absolute;
        z-index: 3;
        left: 39px;
        right: 30px;
        top: 0;
        bottom: 0;
        height: 30px;
        margin: auto 0;
        box-sizing: border-box;
        padding: 0 6px;
        border: 1.5px solid var(--ink);
        border-radius: var(--radius-control);
        background: var(--panel);
        color: var(--ink);
        font: 600 15px/1.3 var(--sans);
    }
    .rename:focus-visible { outline: none; }
    @media (prefers-reduced-motion: reduce) {
        .route.sorting > :global(li) { transition: none; }
    }
</style>
