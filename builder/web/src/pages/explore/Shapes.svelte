<!-- The shapes that the rider accepts: loop, there and back, and the two lift shapes where lifts can apply. A lift shape
     counts, and shows as pressed, only while lifts are on; a click on it turns lifts on. At least one shape that counts
     stays on. -->
<script lang="ts">
    import { SHAPES, type Query, type Shape } from './search';
    import ShapeIcon from './ShapeIcon.svelte';
    import { shapeLabel } from './words';

    let { query, lifts, onchange }: {
        query: Query;
        /** Lifts can apply: the release has facts files. */
        lifts: boolean;
        onchange: (change: Partial<Query>) => void;
    } = $props();

    const lift = (shape: Shape) => shape === 'liftDown' || shape === 'liftUp';
    const counted = $derived(SHAPES.filter(shape => query.lift || !lift(shape)));
    const on = $derived(counted.filter(shape => query.shapes.includes(shape)));

    function toggle(shape: Shape) {
        if (!counted.includes(shape)) return onchange({ lift: 'helps', shapes: SHAPES.filter(one => one === shape || on.includes(one)) });
        const next = query.shapes.includes(shape) ? query.shapes.filter(one => one !== shape) : SHAPES.filter(one => one === shape || query.shapes.includes(one));
        if (next.some(one => counted.includes(one))) onchange({ shapes: next });
    }
</script>

<div class="tiles">
    {#each SHAPES.filter(shape => lifts || !lift(shape)) as shape (shape)}
        {@const pressed = on.includes(shape)}
        <button type="button" class="obc-key obc-lamp tile" aria-pressed={pressed} title={pressed && on.length === 1 ? 'Keep at least one shape' : undefined}
            onclick={() => toggle(shape)}><ShapeIcon {shape} />{shapeLabel(shape, query.activity)}</button>
    {/each}
</div>

<style>
    .tiles {
        display: grid;
        grid-template-columns: 1fr 1fr;
        gap: 8px;
    }
    /* A key with its shape on the left; a long name takes two lines. */
    .obc-key.tile {
        justify-content: flex-start;
        height: auto;
        min-height: 40px;
        padding: 4px 10px;
        font-size: 14px;
        text-align: left;
        white-space: normal;
    }
    .tile :global(svg) {
        flex: none;
    }
</style>
